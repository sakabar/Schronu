use super::interface::TaskRepositoryTrait;
use super::schedule_use_case::{
    format_scheduled_task_display_name, get_schedule, scheduled_end_by_occurrence,
    scheduled_logical_dates, select_scheduled_task_within_minutes, ScheduleOccurrenceKey,
    ScheduledTaskView,
};
use super::task_use_case::{
    complete_task, defer_routine_task, get_task, ApplicationError, CompleteTaskInput, TaskFactory,
};
use crate::entity::task::{ProjectCategory, RepetitionAnchor, Status, TaskAttr, TaskHandle};
use crate::test_support::TestTaskRepository;
use chrono::{DateTime, Datelike, Duration, FixedOffset, Local, NaiveDate, NaiveTime, TimeZone};
use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use uuid::Uuid;

#[path = "projected_recurrence_contract_tests.rs"]
mod projected_recurrence_contract_tests;

fn fixed_now() -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap()
}

#[test]
fn zero_work_tasks_wait_for_the_preceding_task_without_consuming_time() {
    let now = fixed_now();
    let preceding = task_with_schedule("preceding", now, 90 * 60, 3);
    let zero_first = task_with_schedule("zero-first", now, 600, 2);
    zero_first.set_actual_work_seconds(600).unwrap();
    let zero_second = task_with_schedule("zero-second", now, 0, 1);
    let ids = [&preceding, &zero_first, &zero_second].map(|task| task.get_id().unwrap());
    let repository = TestTaskRepository::new(vec![preceding, zero_first, zero_second], now);

    let schedule = get_schedule(&repository).unwrap();

    assert_eq!(schedule.len(), 3);
    assert_eq!(
        schedule
            .iter()
            .map(|row| row.actual_task_id().unwrap())
            .collect::<Vec<_>>(),
        ids
    );
    assert_eq!(schedule[0].scheduled_start, now);
    let end = now + Duration::minutes(90);
    assert_eq!(schedule[0].scheduled_end, end);
    for row in &schedule[1..] {
        assert_eq!(row.scheduled_start, end);
        assert_eq!(row.scheduled_end, end);
        assert_eq!(row.scheduled_work_seconds, 0);
        assert_eq!(row.total_work_seconds, 0);
    }
    assert_eq!(repository.save_count(), 0);
}

#[test]
fn 数値選定は分割片ではなくtask全体の残作業を比較し同値では予定順を守る() {
    let now = fixed_now();
    let task = task_with_schedule("候補", now, 90 * 60, 1);
    let repository = TestTaskRepository::new(vec![task.clone()], now);
    let view = get_task(&repository, task.get_id().unwrap())
        .unwrap()
        .unwrap();
    let segment = |seconds| ScheduledTaskView {
        logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        occurrence: ScheduleOccurrenceKey::Actual { task_id: view.id },
        task: view.clone().into(),
        first_available_time: now,
        scheduled_start: now,
        scheduled_end: now + Duration::seconds(seconds),
        scheduled_work_seconds: seconds,
        total_work_seconds: 90 * 60,
        rank: 0,
    };
    let schedule = vec![
        segment(10 * 60),
        segment(29 * 60),
        segment(29 * 60),
        segment(30 * 60),
    ];

    assert_eq!(
        select_scheduled_task_within_minutes(&schedule, now, 30),
        Ok(None)
    );
    assert_eq!(
        select_scheduled_task_within_minutes(&schedule, now, 91),
        Ok(Some(0))
    );
    assert_eq!(
        select_scheduled_task_within_minutes(&schedule, now, 10),
        Ok(None)
    );
    assert_eq!(
        select_scheduled_task_within_minutes(&schedule, now, 0),
        Ok(None)
    );
}

#[test]
fn 数値選定は未来開始と翌日境界と相手待ちと親と予測を除外する() {
    let now = fixed_now();
    let task = task_with_schedule("候補", now, 20 * 60, 1);
    let repository = TestTaskRepository::new(vec![task.clone()], now);
    let view = get_task(&repository, task.get_id().unwrap())
        .unwrap()
        .unwrap();
    let base = ScheduledTaskView {
        logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        occurrence: ScheduleOccurrenceKey::Actual { task_id: view.id },
        task: view.into(),
        first_available_time: now,
        scheduled_start: now,
        scheduled_end: now + Duration::minutes(20),
        scheduled_work_seconds: 20 * 60,
        total_work_seconds: 20 * 60,
        rank: 0,
    };
    let mut future_start = base.clone();
    future_start.task.start_time = now + Duration::minutes(1);
    let mut future_schedule = base.clone();
    future_schedule.scheduled_start =
        super::daily_capacity::try_next_logical_date_start(now).unwrap();
    future_schedule.scheduled_end = future_schedule.scheduled_start + Duration::minutes(20);
    let mut waiting = base.clone();
    waiting.task.is_on_other_side = true;
    let mut parent = base.clone();
    parent.rank = 1;
    let mut projected = base.clone();
    projected.occurrence = ScheduleOccurrenceKey::Projected {
        source_task_id: base.actual_task_id().unwrap(),
        deadline: now + Duration::days(1),
    };

    assert_eq!(
        select_scheduled_task_within_minutes(
            &[
                future_start,
                future_schedule,
                waiting,
                parent,
                projected,
                base
            ],
            now,
            30,
        ),
        Ok(Some(5))
    );
}

#[test]
fn scheduled_task_display_nameは分割判定と分切り上げを一意に適用する() {
    assert_eq!(
        format_scheduled_task_display_name("タスク", 10 * 60, 15 * 60),
        "<10/15>タスク"
    );
    assert_eq!(
        format_scheduled_task_display_name("タスク", 10 * 60 + 1, 15 * 60 + 1),
        "<11/16>タスク"
    );
    assert_eq!(
        format_scheduled_task_display_name("タスク", 15 * 60, 15 * 60),
        "タスク"
    );
    assert_eq!(
        format_scheduled_task_display_name("タスク", 20 * 60, 15 * 60),
        "タスク"
    );
}

#[test]
fn schedule_use_caseの型境界を固定する() {
    fn assert_contract(
        _schedule: fn(&dyn TaskRepositoryTrait) -> Result<Vec<ScheduledTaskView>, ApplicationError>,
    ) {
    }

    assert_contract(get_schedule);
}

#[test]
fn scheduled_segment_metadataは06時境界と入力順とrankに対応する() {
    let day = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
    let boundary = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let repository = TestTaskRepository::new(
        vec![task_with_schedule("metadata", boundary, 15 * 60, 1)],
        boundary,
    );
    let task = get_task(&repository, repository.projects()[0].get_id().unwrap())
        .unwrap()
        .unwrap();
    let segment = |scheduled_start, rank| ScheduledTaskView {
        logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        occurrence: ScheduleOccurrenceKey::Actual { task_id: task.id },
        task: task.clone().into(),
        first_available_time: scheduled_start,
        scheduled_start,
        scheduled_end: scheduled_start + Duration::minutes(15),
        scheduled_work_seconds: 15 * 60,
        total_work_seconds: 15 * 60,
        rank,
    };
    let schedule = vec![
        segment(boundary, 0),
        segment(boundary - Duration::minutes(1), 1),
        segment(boundary + Duration::days(1), 0),
    ];

    assert_eq!(
        scheduled_logical_dates(&schedule),
        Ok(vec![day, day.pred_opt().unwrap(), day.succ_opt().unwrap()])
    );
    assert!(schedule[0].is_leaf());
    assert!(!schedule[1].is_leaf());
    assert!(schedule[2].is_leaf());
}

#[test]
fn get_scheduleは借用競合をtask_tree_errorとして返す() {
    let task = crate::test_support::new_task_handle("借用競合").unwrap();
    let repository = TestTaskRepository::new(vec![task.clone()], fixed_now());

    let actual = task.with_exclusive_data_borrow_for_test(|| get_schedule(&repository));

    assert_eq!(
        actual,
        Err(super::task_use_case::ApplicationError::TaskTree(
            crate::entity::task::TaskTreeError::Borrow
        ))
    );
}

fn task_with_schedule(
    name: &str,
    start: DateTime<Local>,
    work_seconds: i64,
    priority: i64,
) -> TaskHandle {
    let task = crate::test_support::new_task_handle(name).unwrap();
    task.sync_clock(start).unwrap();
    task.set_start_time(start).unwrap();
    task.set_estimated_work_seconds(work_seconds).unwrap();
    task.set_priority(priority).unwrap();
    task
}

fn repeating_task_with_current_occurrence(
    now: DateTime<Local>,
    interval_days: i64,
    anchor: RepetitionAnchor,
) -> (TaskHandle, TaskHandle) {
    let parent = task_with_schedule("筋トレ", now, 15 * 60, 7);
    parent
        .set_repetition_interval_days_opt(Some(interval_days))
        .unwrap();
    parent.set_repetition_anchor(anchor).unwrap();
    parent.set_atomic(true).unwrap();
    parent
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(18, 0, 0).unwrap()))
        .unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(23, 0, 0).unwrap()))
        .unwrap();

    let mut current_attr = TaskAttr::with_identity("筋トレ(8/11)", Uuid::new_v4(), now);
    current_attr.set_start_time(now);
    current_attr
        .set_deadline_time_opt(Some(Local.with_ymd_and_hms(2026, 8, 11, 23, 0, 0).unwrap()))
        .unwrap();
    current_attr.set_estimated_work_seconds(15 * 60);
    current_attr.set_atomic(true);
    let current = parent.create_as_last_child(current_attr);
    (parent, current)
}

fn append_repeating_occurrence(
    parent: &TaskHandle,
    now: DateTime<Local>,
    deadline: DateTime<Local>,
) -> TaskHandle {
    let mut attr = TaskAttr::with_identity(
        &format!("繰返実体({}/{})", deadline.month(), deadline.day()),
        Uuid::new_v4(),
        now,
    );
    attr.set_start_time(deadline - Duration::hours(5));
    attr.set_deadline_time_opt(Some(deadline)).unwrap();
    attr.set_estimated_work_seconds(15 * 60);
    attr.set_atomic(true);
    parent.create_as_last_child(attr)
}

#[test]
fn get_scheduleは3日周期を28日窓へ現在回を含む10回展開する() {
    let now = fixed_now();
    let (parent, current) =
        repeating_task_with_current_occurrence(now, 3, RepetitionAnchor::Deadline);
    let repository = TestTaskRepository::new(vec![parent], now);

    let schedule = get_schedule(&repository).unwrap();

    assert_eq!(schedule.len(), 10);
    assert_eq!(
        schedule
            .iter()
            .filter(|segment| segment.actual_task_id() == Some(current.get_id().unwrap()))
            .count(),
        1
    );
    let deadlines = schedule
        .iter()
        .map(|segment| segment.task.deadline_time.unwrap().date_naive())
        .collect::<Vec<_>>();
    assert_eq!(
        deadlines.first().copied(),
        Some(NaiveDate::from_ymd_opt(2026, 8, 11).unwrap())
    );
    assert_eq!(
        deadlines.last().copied(),
        Some(NaiveDate::from_ymd_opt(2026, 9, 7).unwrap())
    );
    assert!(!deadlines.contains(&NaiveDate::from_ymd_opt(2026, 9, 8).unwrap()));
}

#[test]
fn get_scheduleは窓内の7日連続実体回を全て起点に28日を毎日埋める() {
    let now = fixed_now();
    let (parent, _) = repeating_task_with_current_occurrence(now, 7, RepetitionAnchor::Deadline);
    for offset in 1..7 {
        append_repeating_occurrence(
            &parent,
            now,
            Local
                .with_ymd_and_hms(2026, 8, 11 + offset, 23, 0, 0)
                .unwrap(),
        );
    }
    let repository = TestTaskRepository::new(vec![parent], now);

    let schedule = get_schedule(&repository).unwrap();
    let deadlines = schedule
        .iter()
        .map(|item| item.task.deadline_time.unwrap())
        .collect::<HashSet<_>>();
    let dates = deadlines
        .iter()
        .map(|deadline| deadline.date_naive())
        .collect::<HashSet<_>>();

    assert_eq!(deadlines.len(), 28);
    assert_eq!(
        schedule.iter().filter(|item| !item.is_projected()).count(),
        7
    );
    assert_eq!(
        schedule.iter().filter(|item| item.is_projected()).count(),
        21
    );
    assert_eq!(
        dates,
        (0..28)
            .map(|offset| now.date_naive() + Duration::days(offset))
            .collect::<HashSet<_>>()
    );
}

#[test]
fn get_scheduleは1日周期の複数実体回から同じdeadlineを重複投影しない() {
    let now = fixed_now();
    let (parent, _) = repeating_task_with_current_occurrence(now, 1, RepetitionAnchor::Deadline);
    append_repeating_occurrence(
        &parent,
        now,
        Local.with_ymd_and_hms(2026, 8, 12, 23, 0, 0).unwrap(),
    );
    let repository = TestTaskRepository::new(vec![parent], now);

    let schedule = get_schedule(&repository).unwrap();
    let deadlines = schedule
        .iter()
        .map(|item| item.task.deadline_time.unwrap())
        .collect::<HashSet<_>>();

    assert_eq!(schedule.len(), 28);
    assert_eq!(deadlines.len(), 28);
    assert_eq!(
        schedule.iter().filter(|item| !item.is_projected()).count(),
        2
    );
    assert_eq!(
        schedule.iter().filter(|item| item.is_projected()).count(),
        26
    );
}

#[test]
fn get_scheduleは同じlogical_dateでも異なるdeadline時刻の実体回と仮想回を保持する() {
    let now = fixed_now();
    let (parent, current) =
        repeating_task_with_current_occurrence(now, 1, RepetitionAnchor::Deadline);
    let actual_on_next_day = append_repeating_occurrence(
        &parent,
        now,
        Local.with_ymd_and_hms(2026, 8, 12, 22, 0, 0).unwrap(),
    );
    let current_id = current.get_id().unwrap();
    let actual_on_next_day_id = actual_on_next_day.get_id().unwrap();
    let repository = TestTaskRepository::new(vec![parent], now);

    let schedule = get_schedule(&repository).unwrap();
    let actual_ids = schedule
        .iter()
        .filter_map(|item| item.actual_task_id())
        .collect::<HashSet<_>>();
    let deadlines = schedule
        .iter()
        .map(|item| item.task.deadline_time.unwrap())
        .collect::<HashSet<_>>();

    assert_eq!(
        actual_ids,
        HashSet::from([current_id, actual_on_next_day_id])
    );
    assert!(deadlines.contains(&Local.with_ymd_and_hms(2026, 8, 12, 22, 0, 0).unwrap()));
    assert!(schedule.iter().any(|item| {
        item.is_projected()
            && item.task.deadline_time
                == Some(Local.with_ymd_and_hms(2026, 8, 12, 23, 0, 0).unwrap())
    }));
    assert_eq!(schedule.len(), 29);
    assert_eq!(deadlines.len(), 29);
    assert_eq!(
        schedule.iter().filter(|item| item.is_projected()).count(),
        27
    );
}

#[test]
fn get_scheduleは窓より後の実体回で窓内の投影を抑止しない() {
    let now = fixed_now();
    let (parent, _) = repeating_task_with_current_occurrence(now, 1, RepetitionAnchor::Deadline);
    append_repeating_occurrence(
        &parent,
        now,
        Local.with_ymd_and_hms(2026, 9, 8, 23, 0, 0).unwrap(),
    );
    let repository = TestTaskRepository::new(vec![parent], now);

    let schedule = get_schedule(&repository).unwrap();
    let in_window = schedule
        .iter()
        .filter(|item| {
            let date = item.task.deadline_time.unwrap().date_naive();
            (now.date_naive()..now.date_naive() + Duration::days(28)).contains(&date)
        })
        .collect::<Vec<_>>();
    let deadlines = in_window
        .iter()
        .map(|item| item.task.deadline_time.unwrap())
        .collect::<HashSet<_>>();

    assert_eq!(in_window.len(), 28);
    assert_eq!(deadlines.len(), 28);
    assert_eq!(
        in_window.iter().filter(|item| item.is_projected()).count(),
        27
    );
}

#[test]
fn get_scheduleの仮想回はcompletion基準でも現在期限から一定周期で展開する() {
    let now = fixed_now();
    let (parent, _) = repeating_task_with_current_occurrence(now, 3, RepetitionAnchor::Completion);
    let repository = TestTaskRepository::new(vec![parent], now);

    let deadlines = get_schedule(&repository)
        .unwrap()
        .into_iter()
        .map(|segment| segment.task.deadline_time.unwrap().date_naive())
        .collect::<Vec<_>>();

    assert_eq!(
        deadlines,
        (0..10)
            .map(|index| NaiveDate::from_ymd_opt(2026, 8, 11).unwrap() + Duration::days(index * 3))
            .collect::<Vec<_>>()
    );
}

#[test]
fn overnight_daily_repetition_advances_and_matches_the_materialized_occurrence() {
    let date_time = |day, hour| Local.with_ymd_and_hms(2026, 9, day, hour, 0, 0).unwrap();
    let now = date_time(21, 12);
    for (anchor, advance) in [
        (RepetitionAnchor::Deadline, 0),
        (RepetitionAnchor::Completion, 1),
    ] {
        let parent = task_with_schedule("反復タスク", now, 15 * 60, 1);
        parent.set_repetition_interval_days_opt(Some(1)).unwrap();
        parent.set_repetition_anchor(anchor).unwrap();
        parent.set_fixed_start(true).unwrap();
        parent.set_days_in_advance(i64::from(advance)).unwrap();
        parent
            .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(1, 0, 0).unwrap()))
            .unwrap();
        parent
            .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(5, 0, 0).unwrap()))
            .unwrap();
        let current = append_repeating_occurrence(&parent, now, date_time(22, 5));
        let mut repository = TestTaskRepository::new(vec![parent.clone()], now);
        let schedule = get_schedule(&repository).unwrap();
        let mut projected: Vec<_> = schedule.iter().filter(|item| item.is_projected()).collect();
        projected.sort_by_key(|item| item.task.deadline_time);
        assert_eq!(projected.len(), 27);
        assert_eq!(projected[0].task.start_time, date_time(23 - advance, 1));
        assert_eq!(projected[0].task.deadline_time, Some(date_time(23, 5)));
        assert_eq!(projected[1].task.deadline_time, Some(date_time(24, 5)));
        assert_eq!(projected[0].task.name, "反復タスク(9/22)");

        let next_id = Uuid::new_v4();
        let mut generate_id = || next_id;
        complete_task(
            &mut repository,
            CompleteTaskInput {
                task_id: current.get_id().unwrap(),
                finished_at: date_time(22, 4),
                additional_actual_work_seconds: 0,
                expected_actual_work_seconds: None,
            },
            &mut TaskFactory::new(now, &mut generate_id),
            &mut crate::test_support::TestFreeTimeManager::new(24 * 60),
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        )
        .unwrap();
        let next = parent.get_by_id(next_id).unwrap().unwrap();
        assert_eq!(next.get_start_time().unwrap(), projected[0].task.start_time);
        assert_eq!(
            next.get_deadline_time_opt().unwrap(),
            projected[0].task.deadline_time
        );
        let occurrences = get_schedule(&repository).unwrap();
        let matching: Vec<_> = occurrences
            .iter()
            .filter(|item| item.task.deadline_time == Some(date_time(23, 5)))
            .collect();
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].actual_task_id(), Some(next_id));

        defer_routine_task(&mut repository, next_id).unwrap();
        assert_eq!(next.get_start_time().unwrap(), date_time(24 - advance, 1));
        assert_eq!(
            next.get_deadline_time_opt().unwrap(),
            Some(date_time(24, 5))
        );
    }
}

#[test]
fn get_scheduleの仮想回はsemantic_identityを持ちrepository_task_idを持たない() {
    let now = fixed_now();
    let (parent, current) =
        repeating_task_with_current_occurrence(now, 3, RepetitionAnchor::Deadline);
    let parent_id = parent.get_id().unwrap();
    let current_id = current.get_id().unwrap();
    let repository = TestTaskRepository::new(vec![parent], now);

    let schedule = get_schedule(&repository).unwrap();
    let ends = scheduled_end_by_occurrence(&schedule);

    assert_eq!(ends.len(), 10);
    assert_eq!(
        schedule
            .iter()
            .filter_map(|item| item.actual_task_id())
            .collect::<Vec<_>>(),
        vec![current_id]
    );
    for projected in schedule.iter().filter(|item| item.is_projected()) {
        assert_eq!(projected.actual_task_id(), None);
        assert_eq!(projected.source_task_id(), parent_id);
        assert!(serde_json::to_value(&projected.task)
            .unwrap()
            .get("id")
            .is_none());
        assert!(matches!(
            projected.occurrence,
            ScheduleOccurrenceKey::Projected { source_task_id, .. } if source_task_id == parent_id
        ));
    }
}

#[test]
fn get_scheduleはfixed_atomic_days_in_advanceを仮想回へ反映する() {
    let now = fixed_now();
    let (parent, _) = repeating_task_with_current_occurrence(now, 3, RepetitionAnchor::Deadline);
    let parent_id = parent.get_id().unwrap();
    parent.set_fixed_start(true).unwrap();
    parent.set_atomic(true).unwrap();
    parent.set_days_in_advance(2).unwrap();
    parent.set_priority(42).unwrap();
    parent
        .set_project_category_opt(Some(ProjectCategory::Recovery))
        .unwrap();
    parent.set_estimated_work_seconds(1_234).unwrap();
    let repository = TestTaskRepository::new(vec![parent], now);

    let first_projected = get_schedule(&repository)
        .unwrap()
        .into_iter()
        .find(|item| {
            matches!(
                item.occurrence,
                ScheduleOccurrenceKey::Projected { source_task_id, deadline }
                    if source_task_id == parent_id
                        && deadline.date_naive() == NaiveDate::from_ymd_opt(2026, 8, 14).unwrap()
            )
        })
        .unwrap();

    assert!(first_projected.task.fixed_start);
    assert!(first_projected.task.atomic);
    assert_eq!(first_projected.task.priority, 42);
    assert_eq!(
        first_projected.task.project_category,
        Some(ProjectCategory::Recovery)
    );
    assert_eq!(first_projected.task.estimated_work_seconds, 1_234);
    assert_eq!(first_projected.task.actual_work_seconds, 0);
    assert_eq!(first_projected.task.repetition_interval_days, Some(3));
    assert_eq!(first_projected.task.days_in_advance, 2);
    assert_eq!(
        first_projected.task.repetition_start_time,
        Some(NaiveTime::from_hms_opt(18, 0, 0).unwrap())
    );
    assert_eq!(
        first_projected.task.repetition_deadline_time,
        Some(NaiveTime::from_hms_opt(23, 0, 0).unwrap())
    );
    assert_eq!(
        first_projected.task.start_time,
        Local.with_ymd_and_hms(2026, 8, 12, 18, 0, 0).unwrap()
    );
    assert_eq!(
        first_projected.scheduled_start,
        first_projected.task.start_time
    );
}

#[test]
fn get_scheduleは期限が窓内なら混雑で窓外へ終了する仮想回も保持する() {
    let now = fixed_now();
    let (parent, _) = repeating_task_with_current_occurrence(now, 27, RepetitionAnchor::Deadline);
    let parent_id = parent.get_id().unwrap();
    parent.set_fixed_start(true).unwrap();
    parent.set_estimated_work_seconds(2 * 24 * 60 * 60).unwrap();
    let repository = TestTaskRepository::new(vec![parent], now);

    let projected = get_schedule(&repository)
        .unwrap()
        .into_iter()
        .find(|item| item.is_projected())
        .unwrap();

    assert_eq!(projected.source_task_id(), parent_id);
    assert_eq!(
        projected.task.deadline_time.unwrap().date_naive(),
        NaiveDate::from_ymd_opt(2026, 9, 7).unwrap()
    );
    assert!(projected.scheduled_end > Local.with_ymd_and_hms(2026, 9, 8, 6, 0, 0).unwrap());
}

#[test]
fn get_scheduleは空の反復親から展開せず永続回と同じdeadlineを重複投影しない() {
    let now = fixed_now();
    let empty_parent = task_with_schedule("空", now, 15 * 60, 1);
    empty_parent
        .set_repetition_interval_days_opt(Some(3))
        .unwrap();
    let empty_repository = TestTaskRepository::new(vec![empty_parent], now);
    assert!(get_schedule(&empty_repository).unwrap().is_empty());

    let (parent, _) = repeating_task_with_current_occurrence(now, 3, RepetitionAnchor::Deadline);
    let mut latest_attr = TaskAttr::with_identity("筋トレ(8/14)", Uuid::new_v4(), now);
    latest_attr.set_start_time(now + Duration::days(3));
    latest_attr
        .set_deadline_time_opt(Some(Local.with_ymd_and_hms(2026, 8, 14, 23, 0, 0).unwrap()))
        .unwrap();
    latest_attr.set_estimated_work_seconds(15 * 60);
    latest_attr.set_atomic(true);
    let latest = parent.create_as_last_child(latest_attr);
    let latest_id = latest.get_id().unwrap();
    let repository = TestTaskRepository::new(vec![parent], now);
    let schedule = get_schedule(&repository).unwrap();

    assert!(schedule
        .iter()
        .any(|item| item.actual_task_id() == Some(latest_id)));
    assert!(!schedule.iter().any(|item| {
        matches!(
            item.occurrence,
            ScheduleOccurrenceKey::Projected { deadline, .. }
                if deadline.date_naive() == NaiveDate::from_ymd_opt(2026, 8, 14).unwrap()
        )
    }));
}

#[test]
fn get_scheduleは古いfrontierから最初の窓内回まで一定時間で飛ばす() {
    let now = fixed_now();
    let parent = task_with_schedule("日課", now, 15 * 60, 1);
    parent.set_repetition_interval_days_opt(Some(1)).unwrap();
    parent.set_atomic(true).unwrap();
    parent
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(18, 0, 0).unwrap()))
        .unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(23, 0, 0).unwrap()))
        .unwrap();
    let old_deadline = Local.with_ymd_and_hms(2000, 1, 1, 23, 0, 0).unwrap();
    let mut old_attr = TaskAttr::with_identity("日課(1/1)", Uuid::new_v4(), old_deadline);
    old_attr.set_start_time(old_deadline - Duration::hours(1));
    old_attr.set_deadline_time_opt(Some(old_deadline)).unwrap();
    old_attr.set_estimated_work_seconds(15 * 60);
    old_attr.set_atomic(true);
    parent.create_as_last_child(old_attr);
    let repository = TestTaskRepository::new(vec![parent], now);

    let schedule = get_schedule(&repository).unwrap();
    let projected_dates = schedule
        .iter()
        .filter(|item| item.is_projected())
        .map(|item| item.task.deadline_time.unwrap().date_naive())
        .collect::<Vec<_>>();

    assert_eq!(projected_dates.len(), 28);
    assert_eq!(
        projected_dates.first().copied(),
        Some(NaiveDate::from_ymd_opt(2026, 8, 11).unwrap())
    );
    assert_eq!(
        projected_dates.last().copied(),
        Some(NaiveDate::from_ymd_opt(2026, 9, 7).unwrap())
    );
}

#[test]
fn complete_task後はcompletion基準の新しい実体回から重複なく再展開する() {
    let now = fixed_now();
    let (parent, current) =
        repeating_task_with_current_occurrence(now, 3, RepetitionAnchor::Completion);
    let current_id = current.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent], now);
    let finished_at = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let mut next_id = || Uuid::new_v4();
    let mut factory = TaskFactory::new(finished_at, &mut next_id);

    let output = complete_task(
        &mut repository,
        CompleteTaskInput {
            task_id: current_id,
            finished_at,
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
        &mut factory,
        &mut crate::test_support::TestFreeTimeManager::new(24 * 60),
        crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();
    let next_id = output.next_repetition_task_id.unwrap();
    let schedule = get_schedule(&repository).unwrap();
    let shifted_deadline = NaiveDate::from_ymd_opt(2026, 8, 15).unwrap();

    assert_eq!(
        schedule
            .iter()
            .filter(|item| item.task.deadline_time.unwrap().date_naive() == shifted_deadline)
            .count(),
        1
    );
    assert!(schedule
        .iter()
        .any(|item| item.actual_task_id() == Some(next_id)));
    assert!(!schedule.iter().any(|item| {
        matches!(
            item.occurrence,
            ScheduleOccurrenceKey::Projected { deadline, .. }
                if deadline.date_naive() == shifted_deadline
        )
    }));
}

#[test]
fn get_schedule_slackに余裕があればpriorityを優先しdoneを除外する() {
    let now = fixed_now();
    let deadline_task = task_with_schedule("締切あり", now, 15 * 60, 1);
    deadline_task
        .set_deadline_time_opt(Some(now + Duration::hours(2)))
        .unwrap();
    let high_priority_task = task_with_schedule("高優先度", now, 30 * 60, 99);
    let done_task = task_with_schedule("完了済み", now, 10 * 60, 100);
    done_task.set_orig_status(Status::Done).unwrap();
    let repository = TestTaskRepository::new(
        vec![
            high_priority_task.clone(),
            done_task.clone(),
            deadline_task.clone(),
        ],
        now,
    );
    let views_before = repository
        .projects()
        .iter()
        .map(|task| {
            get_task(&repository, task.get_id().unwrap())
                .unwrap()
                .unwrap()
        })
        .collect::<Vec<_>>();

    let actual = get_schedule(&repository).unwrap();

    assert_eq!(actual.len(), 2);
    assert_eq!(
        actual[0].actual_task_id(),
        Some(high_priority_task.get_id().unwrap())
    );
    assert_eq!(actual[0].task.name, "高優先度");
    assert_eq!(actual[0].scheduled_start, now);
    assert_eq!(actual[0].scheduled_end, now + Duration::minutes(30));
    assert_eq!(actual[0].scheduled_work_seconds, 30 * 60);
    assert_eq!(actual[0].total_work_seconds, 30 * 60);
    assert_eq!(actual[0].rank, 0);
    assert_eq!(
        actual[1].actual_task_id(),
        Some(deadline_task.get_id().unwrap())
    );
    assert_eq!(actual[1].scheduled_start, now + Duration::minutes(30));
    assert!(!actual
        .iter()
        .any(|entry| entry.actual_task_id() == Some(done_task.get_id().unwrap())));
    assert_eq!(repository.save_count(), 0);
    assert_eq!(
        repository
            .projects()
            .iter()
            .map(|task| get_task(&repository, task.get_id().unwrap())
                .unwrap()
                .unwrap())
            .collect::<Vec<_>>(),
        views_before
    );
}

#[test]
fn get_schedule_i64最小値付近でも優先度の高いtaskを先に配置する() {
    let now = fixed_now();
    let lowest = task_with_schedule("最低", now, 15 * 60, i64::MIN);
    let next = task_with_schedule("次", now, 15 * 60, i64::MIN + 1);
    let repository = TestTaskRepository::new(vec![lowest.clone(), next.clone()], now);

    let actual = get_schedule(&repository).unwrap();

    assert_eq!(actual[0].actual_task_id(), Some(next.get_id().unwrap()));
    assert_eq!(actual[1].actual_task_id(), Some(lowest.get_id().unwrap()));
}

#[test]
fn get_scheduleは候補の次論理日開始計算不能を伝搬しtaskを変更しない() {
    let local_datetime = NaiveDate::MAX.and_hms_opt(6, 0, 0).unwrap();
    let out_of_range_start = DateTime::<Local>::from_naive_utc_and_offset(
        local_datetime,
        FixedOffset::east_opt(0).unwrap(),
    );
    let first = task_with_schedule("範囲外1", out_of_range_start, 15 * 60, 1);
    let second = task_with_schedule("範囲外2", out_of_range_start, 15 * 60, 2);
    let repository =
        TestTaskRepository::new(vec![first.clone(), second.clone()], out_of_range_start);
    let original_views = repository
        .projects()
        .iter()
        .map(|task| {
            get_task(&repository, task.get_id().unwrap())
                .unwrap()
                .unwrap()
        })
        .collect::<Vec<_>>();
    let original_revisions = [
        first.get_persistent_mutation_revision().unwrap(),
        second.get_persistent_mutation_revision().unwrap(),
    ];

    let actual = get_schedule(&repository);

    assert_eq!(
        actual,
        Err(
            super::task_use_case::ApplicationError::LogicalDateOutOfRange {
                operation: "next_logical_date_start",
                datetime: out_of_range_start,
            }
        )
    );
    assert_eq!(
        repository
            .projects()
            .iter()
            .map(|task| get_task(&repository, task.get_id().unwrap())
                .unwrap()
                .unwrap())
            .collect::<Vec<_>>(),
        original_views
    );
    assert_eq!(
        [
            first.get_persistent_mutation_revision().unwrap(),
            second.get_persistent_mutation_revision().unwrap(),
        ],
        original_revisions
    );
    assert_eq!(repository.save_count(), 0);
}

#[test]
fn get_scheduleは複数の日時errorからuuid順先頭候補を決定的に返す() {
    let lower_id_datetime = DateTime::<Local>::from_naive_utc_and_offset(
        NaiveDate::MAX.and_hms_opt(6, 0, 0).unwrap(),
        FixedOffset::east_opt(0).unwrap(),
    );
    let higher_id_datetime = DateTime::<Local>::from_naive_utc_and_offset(
        NaiveDate::MAX.and_hms_opt(7, 0, 0).unwrap(),
        FixedOffset::east_opt(0).unwrap(),
    );
    let lower_id = Uuid::from_u128(1);
    let higher_id = Uuid::from_u128(2);
    let lower_id_task = TaskHandle::with_identity("低UUID", lower_id, fixed_now()).unwrap();
    lower_id_task.sync_clock(lower_id_datetime).unwrap();
    lower_id_task.set_start_time(lower_id_datetime).unwrap();
    lower_id_task.set_estimated_work_seconds(15 * 60).unwrap();
    let higher_id_task = TaskHandle::with_identity("高UUID", higher_id, fixed_now()).unwrap();
    higher_id_task.sync_clock(higher_id_datetime).unwrap();
    higher_id_task.set_start_time(higher_id_datetime).unwrap();
    higher_id_task.set_estimated_work_seconds(15 * 60).unwrap();
    let repository = TestTaskRepository::new(vec![higher_id_task, lower_id_task], fixed_now());
    let expected = Err(
        super::task_use_case::ApplicationError::LogicalDateOutOfRange {
            operation: "next_logical_date_start",
            datetime: lower_id_datetime,
        },
    );

    for _ in 0..64 {
        assert_eq!(get_schedule(&repository), expected);
    }
}

#[test]
fn get_schedule_pending解除後に子を配置し親をその後へ置く() {
    let now = fixed_now();
    let parent = task_with_schedule("親", now, 0, 5);
    let mut child_attr = crate::test_support::new_task_attr("子");
    child_attr.set_estimated_work_seconds(15 * 60);
    child_attr.set_start_time(now);
    let child = parent.create_as_last_child(child_attr);
    child.sync_clock(now).unwrap();
    child.set_pending_until(now + Duration::hours(2)).unwrap();
    child.set_orig_status(Status::Pending).unwrap();
    let repository = TestTaskRepository::new(vec![parent.clone()], now);

    let actual = get_schedule(&repository).unwrap();
    let child_schedule = actual
        .iter()
        .find(|entry| entry.actual_task_id() == Some(child.get_id().unwrap()))
        .unwrap();
    let parent_schedule = actual
        .iter()
        .find(|entry| entry.actual_task_id() == Some(parent.get_id().unwrap()))
        .unwrap();

    assert_eq!(
        child_schedule.first_available_time,
        now + Duration::hours(2)
    );
    assert_eq!(child_schedule.scheduled_start, now + Duration::hours(2));
    assert_eq!(
        parent_schedule.scheduled_start,
        child_schedule.scheduled_end
    );
    assert_eq!(parent_schedule.rank, 1);
}

#[test]
fn get_schedule_非atomic_taskを未来の高優先度taskの前後へ分割する() {
    let now = fixed_now();
    let low_priority = task_with_schedule("低優先度", now + Duration::hours(1), 10 * 3600, 88);
    let high_priority = task_with_schedule("高優先度", now + Duration::hours(6), 3600, 89);
    let repository =
        TestTaskRepository::new(vec![low_priority.clone(), high_priority.clone()], now);

    let actual = get_schedule(&repository).unwrap();
    let low_segments = actual
        .iter()
        .filter(|entry| entry.actual_task_id() == Some(low_priority.get_id().unwrap()))
        .collect::<Vec<_>>();

    assert_eq!(low_segments.len(), 2);
    assert_eq!(low_segments[0].scheduled_start, now + Duration::hours(1));
    assert_eq!(low_segments[0].scheduled_end, now + Duration::hours(6));
    assert_eq!(low_segments[1].scheduled_start, now + Duration::hours(7));
    assert_eq!(low_segments[1].scheduled_end, now + Duration::hours(12));
    assert_eq!(
        low_segments
            .iter()
            .map(|entry| entry.scheduled_work_seconds)
            .sum::<i64>(),
        10 * 3600
    );
}

#[test]
fn get_schedule_atomic_taskを分割せず連続枠へ配置する() {
    let now = fixed_now();
    let atomic_task = task_with_schedule("atomic", now + Duration::hours(1), 10 * 3600, 88);
    atomic_task.set_atomic(true).unwrap();
    let high_priority = task_with_schedule("高優先度", now + Duration::hours(6), 3600, 89);
    let repository = TestTaskRepository::new(vec![atomic_task.clone(), high_priority], now);

    let actual = get_schedule(&repository).unwrap();
    let atomic_segments = actual
        .iter()
        .filter(|entry| entry.actual_task_id() == Some(atomic_task.get_id().unwrap()))
        .collect::<Vec<_>>();

    assert_eq!(atomic_segments.len(), 1);
    assert_eq!(atomic_segments[0].scheduled_start, now + Duration::hours(7));
    assert_eq!(atomic_segments[0].scheduled_end, now + Duration::hours(17));
}

#[test]
fn idle_reselects_atomic_task_at_deadline_slack_boundary() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 11, 10, 0).unwrap();
    let deadline = now + Duration::minutes(110);
    let atomic = task_with_schedule("atomic", now, 68 * 60, 5);
    atomic.set_atomic(true).unwrap();
    atomic.set_deadline_time_opt(Some(deadline)).unwrap();
    let higher_priority = task_with_schedule("higher-priority", now, 180, 13);
    higher_priority
        .set_pending_until(now + Duration::seconds(3212))
        .unwrap();
    higher_priority.set_orig_status(Status::Pending).unwrap();
    let atomic_id = atomic.get_id().unwrap();
    let higher_priority_id = higher_priority.get_id().unwrap();
    let repository = TestTaskRepository::new(vec![atomic, higher_priority], now);

    let schedule = get_schedule(&repository).unwrap();

    assert_eq!(schedule.len(), 2);
    let atomic_segment = schedule
        .iter()
        .find(|segment| segment.actual_task_id() == Some(atomic_id))
        .unwrap();
    assert_eq!(atomic_segment.scheduled_start, now + Duration::minutes(42));
    assert_eq!(schedule[0].actual_task_id(), Some(atomic_id));
    assert_eq!(atomic_segment.scheduled_end, deadline);
    assert_eq!(atomic_segment.scheduled_work_seconds, 68 * 60);
    assert_eq!(schedule[1].actual_task_id(), Some(higher_priority_id));
    assert_eq!(schedule[1].scheduled_start, deadline);
}

#[test]
fn get_scheduleはfixed_start属性をpolicyへ渡し指定開始を保持する() {
    let now = fixed_now();
    let flexible = task_with_schedule("flexible", now, 2 * 60 * 60, 99);
    let fixed_start = now + Duration::hours(1);
    let fixed = task_with_schedule("fixed", fixed_start, 60 * 60, 0);
    fixed.set_fixed_start(true).unwrap();
    let repository = TestTaskRepository::new(vec![flexible, fixed.clone()], now);

    let scheduled = get_schedule(&repository).unwrap();
    let fixed_segment = scheduled
        .iter()
        .find(|segment| segment.actual_task_id() == Some(fixed.get_id().unwrap()))
        .unwrap();

    assert_eq!(fixed_segment.scheduled_start, fixed_start);
    assert_eq!(
        fixed_segment.scheduled_end,
        fixed_start + Duration::hours(1)
    );
}

#[test]
fn get_scheduleは反復親のfixed_startを生成用属性として予定から除外する() {
    let now = Local.with_ymd_and_hms(2026, 9, 4, 1, 0, 0).unwrap();
    let parent_start = Local.with_ymd_and_hms(2026, 9, 3, 21, 4, 6).unwrap();
    let parent = task_with_schedule("反復親", parent_start, 15 * 60, 0);
    parent.set_fixed_start(true).unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent
        .set_pending_until(Local.with_ymd_and_hms(2037, 12, 31, 23, 59, 59).unwrap())
        .unwrap();
    parent.set_orig_status(Status::Pending).unwrap();

    let child_start = Local.with_ymd_and_hms(2026, 9, 9, 21, 4, 6).unwrap();
    let mut child_attr = crate::test_support::new_task_attr("既存のflexible子");
    child_attr.set_start_time(child_start);
    child_attr
        .set_deadline_time_opt(Some(
            Local.with_ymd_and_hms(2026, 9, 9, 23, 59, 59).unwrap(),
        ))
        .unwrap();
    let child = parent.create_as_last_child(child_attr);
    let repository = TestTaskRepository::new(vec![parent.clone()], now);

    let schedule = get_schedule(&repository).unwrap();
    let child_schedule = schedule
        .iter()
        .find(|segment| segment.actual_task_id() == Some(child.get_id().unwrap()))
        .unwrap();

    assert_eq!(child_schedule.first_available_time, child_start);
    assert_eq!(child_schedule.scheduled_start, child_start);
    assert!(parent.get_fixed_start().unwrap());
    assert!(!child.get_fixed_start().unwrap());
}

#[test]
fn get_schedule_skips_repeating_task_after_2037_boundary() {
    for now in [
        Local.with_ymd_and_hms(2037, 12, 31, 23, 59, 58).unwrap(),
        Local.with_ymd_and_hms(2037, 12, 31, 23, 59, 59).unwrap(),
        Local.with_ymd_and_hms(2038, 1, 1, 0, 0, 0).unwrap(),
    ] {
        let repeating_task = task_with_schedule("repeating_task", now, 15 * 60, 0);
        repeating_task
            .set_repetition_interval_days_opt(Some(7))
            .unwrap();
        let repository = TestTaskRepository::new(vec![repeating_task], now);

        assert!(get_schedule(&repository).unwrap().is_empty());
    }
}

#[test]
fn get_schedule_stops_at_repeating_task_boundary() {
    let now = fixed_now();
    let root = task_with_schedule("normal ancestor", now, 30 * 60, 0);
    let mut repeating_task_attr = crate::test_support::new_task_attr_at("repeating_task", now);
    repeating_task_attr
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    repeating_task_attr.set_estimated_work_seconds(24 * 60 * 60);
    repeating_task_attr.set_start_time(now + Duration::days(30));
    let repeating_task = root.create_as_last_child(repeating_task_attr);
    let mut occurrence_attr = crate::test_support::new_task_attr_at("occurrence", now);
    occurrence_attr.set_estimated_work_seconds(15 * 60);
    let occurrence = repeating_task.create_as_last_child(occurrence_attr);
    let repository = TestTaskRepository::new(vec![root.clone()], now);

    let schedule = get_schedule(&repository).unwrap();
    let ids = schedule
        .iter()
        .filter_map(|item| item.actual_task_id())
        .collect::<Vec<_>>();
    assert!(ids.contains(&occurrence.get_id().unwrap()));
    assert!(!ids.contains(&root.get_id().unwrap()));
    assert!(!ids.contains(&repeating_task.get_id().unwrap()));
    assert_eq!(
        schedule
            .iter()
            .find(|item| item.actual_task_id() == Some(occurrence.get_id().unwrap()))
            .unwrap()
            .rank,
        0
    );
}

#[test]
fn get_schedule_preserves_normal_ancestor_deadline_across_repeating_boundary() {
    let now = fixed_now();
    let ancestor_deadline = now + Duration::hours(1);
    let root = task_with_schedule("normal ancestor", now, 30 * 60, 0);
    root.set_deadline_time_opt(Some(ancestor_deadline)).unwrap();
    let repeating_task =
        root.create_as_last_child(crate::test_support::new_task_attr_at("repeating task", now));
    repeating_task
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let mut occurrence_attr = crate::test_support::new_task_attr_at("occurrence", now);
    occurrence_attr.set_estimated_work_seconds(15 * 60);
    occurrence_attr.set_start_time(now + Duration::hours(2));
    occurrence_attr
        .set_deadline_time_opt(Some(now + Duration::hours(4)))
        .unwrap();
    let occurrence = repeating_task.create_as_last_child(occurrence_attr);
    let repository = TestTaskRepository::new(vec![root.clone()], now);

    let schedule = get_schedule(&repository).unwrap();
    let occurrence_schedule = schedule
        .iter()
        .find(|item| item.actual_task_id() == Some(occurrence.get_id().unwrap()))
        .unwrap();
    assert!(occurrence_schedule.scheduled_end <= ancestor_deadline);
    assert!(!schedule
        .iter()
        .any(|item| item.actual_task_id() == Some(root.get_id().unwrap())));
}

#[test]
fn get_schedule_excludes_common_ancestor_but_keeps_normal_sibling() {
    let now = fixed_now();
    let root = task_with_schedule("normal ancestor", now, 30 * 60, 0);
    let repeating_task =
        root.create_as_last_child(crate::test_support::new_task_attr_at("repeating task", now));
    repeating_task
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let occurrence = repeating_task
        .create_as_last_child(crate::test_support::new_task_attr_at("occurrence", now));
    let sibling =
        root.create_as_last_child(crate::test_support::new_task_attr_at("normal sibling", now));
    let repository = TestTaskRepository::new(vec![root.clone()], now);

    let schedule = get_schedule(&repository).unwrap();
    let ids = schedule
        .iter()
        .filter_map(|item| item.actual_task_id())
        .collect::<Vec<_>>();
    assert!(ids.contains(&occurrence.get_id().unwrap()));
    assert!(ids.contains(&sibling.get_id().unwrap()));
    assert!(!ids.contains(&repeating_task.get_id().unwrap()));
    assert!(!ids.contains(&root.get_id().unwrap()));
}

#[test]
fn get_schedule_keeps_normal_dependencies_below_repeating_task() {
    let now = fixed_now();
    let root = task_with_schedule("normal ancestor", now, 30 * 60, 0);
    let repeating_task =
        root.create_as_last_child(crate::test_support::new_task_attr_at("repeating task", now));
    repeating_task
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let occurrence = repeating_task
        .create_as_last_child(crate::test_support::new_task_attr_at("occurrence", now));
    let occurrence_child = occurrence.create_as_last_child(crate::test_support::new_task_attr_at(
        "occurrence child",
        now,
    ));
    let repository = TestTaskRepository::new(vec![root.clone()], now);

    let schedule = get_schedule(&repository).unwrap();
    let ids = schedule
        .iter()
        .filter_map(|item| item.actual_task_id())
        .collect::<Vec<_>>();
    assert!(ids.contains(&occurrence_child.get_id().unwrap()));
    assert!(ids.contains(&occurrence.get_id().unwrap()));
    assert!(!ids.contains(&repeating_task.get_id().unwrap()));
    assert!(!ids.contains(&root.get_id().unwrap()));
    assert_eq!(
        schedule
            .iter()
            .find(|item| item.actual_task_id() == Some(occurrence_child.get_id().unwrap()))
            .unwrap()
            .rank,
        0
    );
    assert_eq!(
        schedule
            .iter()
            .find(|item| item.actual_task_id() == Some(occurrence.get_id().unwrap()))
            .unwrap()
            .rank,
        1
    );
}

#[test]
fn get_scheduleは表現不能なfixed_flexible_atomic終了時刻を構造化errorにする() {
    let now = fixed_now();

    for (name, fixed_start, atomic) in [
        ("fixed", true, false),
        ("flexible", false, false),
        ("atomic", false, true),
    ] {
        let task = task_with_schedule(name, now, i64::MAX, 0);
        task.set_fixed_start(fixed_start).unwrap();
        task.set_atomic(atomic).unwrap();
        let task_id = task.get_id().unwrap();
        let repository = TestTaskRepository::new(vec![task], now);

        assert_eq!(
            get_schedule(&repository),
            Err(
                super::task_use_case::ApplicationError::ScheduleTimeOutOfRange {
                    task_id,
                    start_time: now,
                    work_seconds: i64::MAX,
                }
            ),
            "{name} must report an out-of-range schedule segment"
        );
    }
}

#[test]
fn get_scheduleはpending中fixedの日時範囲errorに指定開始を保持する() {
    let now = fixed_now();
    let fixed_start = now + Duration::hours(1);
    let task = task_with_schedule("pending-fixed", fixed_start, i64::MAX, 0);
    task.set_fixed_start(true).unwrap();
    task.set_pending_until(fixed_start + Duration::hours(4))
        .unwrap();
    task.set_orig_status(Status::Pending).unwrap();
    let task_id = task.get_id().unwrap();
    let repository = TestTaskRepository::new(vec![task], now);

    assert_eq!(
        get_schedule(&repository),
        Err(
            super::task_use_case::ApplicationError::ScheduleTimeOutOfRange {
                task_id,
                start_time: fixed_start,
                work_seconds: i64::MAX,
            }
        )
    );
}

#[test]
fn get_scheduleはdependencyを持つfixedの日時範囲errorに指定開始を保持する() {
    let now = fixed_now();
    let fixed_start = now + Duration::hours(1);
    let parent = task_with_schedule("fixed-parent", fixed_start, i64::MAX, 0);
    parent.set_fixed_start(true).unwrap();
    let parent_id = parent.get_id().unwrap();
    let mut child_attr = crate::test_support::new_task_attr("dependency");
    child_attr.set_start_time(now);
    child_attr.set_estimated_work_seconds(2 * 60 * 60);
    parent.create_as_last_child(child_attr);
    let repository = TestTaskRepository::new(vec![parent], now);

    assert_eq!(
        get_schedule(&repository),
        Err(
            super::task_use_case::ApplicationError::ScheduleTimeOutOfRange {
                task_id: parent_id,
                start_time: fixed_start,
                work_seconds: i64::MAX,
            }
        )
    );
}

#[test]
fn get_scheduleはfixedで未使用のpending近傍時刻を加算せず指定windowを返す() {
    let now = fixed_now();
    let fixed_start = now + Duration::hours(1);
    let task = task_with_schedule("pending-fixed", fixed_start, 60 * 60, 0);
    task.set_fixed_start(true).unwrap();
    task.set_pending_until(
        DateTime::<Local>::MAX_UTC
            .with_timezone(&Local)
            .checked_sub_signed(Duration::minutes(30))
            .unwrap(),
    )
    .unwrap();
    task.set_orig_status(Status::Pending).unwrap();
    let task_id = task.get_id().unwrap();
    let repository = TestTaskRepository::new(vec![task], now);

    let schedule = get_schedule(&repository).unwrap();
    let fixed = schedule
        .iter()
        .find(|segment| segment.actual_task_id() == Some(task_id))
        .unwrap();

    assert_eq!(fixed.scheduled_start, fixed_start);
    assert_eq!(fixed.scheduled_end, fixed_start + Duration::hours(1));
}

#[test]
fn get_scheduleはfixedで未使用のdependency近傍時刻を加算せず指定windowを返す() {
    let now = fixed_now();
    let fixed_start = now + Duration::hours(1);
    let parent = task_with_schedule("fixed-parent", fixed_start, 3 * 24 * 60 * 60, 0);
    parent.set_fixed_start(true).unwrap();
    let parent_id = parent.get_id().unwrap();
    let maximum = DateTime::<Local>::MAX_UTC.with_timezone(&Local);
    let child_start = maximum.checked_sub_signed(Duration::days(3)).unwrap();
    let mut child_attr = crate::test_support::new_task_attr("far-dependency");
    child_attr.set_start_time(child_start);
    child_attr.set_estimated_work_seconds(24 * 60 * 60);
    parent.create_as_last_child(child_attr);
    let repository = TestTaskRepository::new(vec![parent], now);

    let schedule = get_schedule(&repository).unwrap();
    let fixed = schedule
        .iter()
        .find(|segment| segment.actual_task_id() == Some(parent_id))
        .unwrap();

    assert_eq!(fixed.scheduled_start, fixed_start);
    assert_eq!(fixed.scheduled_end, fixed_start + Duration::days(3));
}

#[test]
fn get_scheduleはflexible祖先のdeadline補正と子から親の順序を維持する() {
    let now = fixed_now();
    let parent = task_with_schedule("flexible-parent", now, 60 * 60, 0);
    parent
        .set_deadline_time_opt(Some(now + Duration::hours(2)))
        .unwrap();
    let parent_id = parent.get_id().unwrap();
    let mut child_attr = crate::test_support::new_task_attr("flexible-child");
    child_attr.set_start_time(now + Duration::hours(2));
    child_attr.set_estimated_work_seconds(60 * 60);
    let child = parent.create_as_last_child(child_attr);
    let child_id = child.get_id().unwrap();
    let repository = TestTaskRepository::new(vec![parent], now);

    let schedule = get_schedule(&repository).unwrap();
    let child_segment = schedule
        .iter()
        .find(|segment| segment.actual_task_id() == Some(child_id))
        .unwrap();
    let parent_segment = schedule
        .iter()
        .find(|segment| segment.actual_task_id() == Some(parent_id))
        .unwrap();

    assert_eq!(child_segment.scheduled_start, now);
    assert_eq!(child_segment.scheduled_end, now + Duration::hours(1));
    assert_eq!(parent_segment.scheduled_start, child_segment.scheduled_end);
    assert_eq!(parent_segment.scheduled_end, now + Duration::hours(2));
}

#[test]
fn get_scheduleは祖先時刻の既存残秒式とcandidate残秒を区別する() {
    let now = fixed_now();
    let parent = task_with_schedule("parent", now, 60 * 60, 0);
    parent
        .set_deadline_time_opt(Some(now + Duration::hours(2)))
        .unwrap();
    let parent_id = parent.get_id().unwrap();
    let mut child_attr = crate::test_support::new_task_attr("overworked-child");
    child_attr.set_start_time(now + Duration::hours(2));
    child_attr.set_estimated_work_seconds(60 * 60);
    child_attr.set_actual_work_seconds(90 * 60);
    let child = parent.create_as_last_child(child_attr);
    let child_id = child.get_id().unwrap();
    let repository = TestTaskRepository::new(vec![parent], now);

    let schedule = get_schedule(&repository).unwrap();
    let child_segment = schedule
        .iter()
        .find(|segment| segment.actual_task_id() == Some(child_id))
        .unwrap();
    let parent_segment = schedule
        .iter()
        .find(|segment| segment.actual_task_id() == Some(parent_id))
        .unwrap();

    assert_eq!(child_segment.first_available_time, now + Duration::hours(1));
    assert_eq!(
        parent_segment.first_available_time,
        now + Duration::hours(1)
    );
    assert_eq!(child_segment.scheduled_work_seconds, 30 * 60);
    assert_eq!(child_segment.scheduled_start, now + Duration::hours(1));
    assert_eq!(parent_segment.scheduled_start, now + Duration::minutes(90));
}

#[test]
fn get_scheduleは巨大な見積超過を中間計算overflowと誤認しない() {
    const ESTIMATED_WORK_SECONDS: i64 = 9_223_372_036_854_775_800;
    const ACTUAL_WORK_SECONDS: i64 = ESTIMATED_WORK_SECONDS + 1;

    let now = fixed_now();
    let task = task_with_schedule("残作業overflow", now, ESTIMATED_WORK_SECONDS, 0);
    task.set_actual_work_seconds(ACTUAL_WORK_SECONDS).unwrap();
    let task_id = task.get_id().unwrap();
    let repository = TestTaskRepository::new(vec![task.clone()], now);
    let original_view = get_task(&repository, task_id).unwrap().unwrap();
    let original_revision = task.get_persistent_mutation_revision().unwrap();

    let result = catch_unwind(AssertUnwindSafe(|| get_schedule(&repository)))
        .expect("remaining work calculation must not panic");
    assert!(
        matches!(
            result,
            Err(super::task_use_case::ApplicationError::ScheduleTimeOutOfRange { .. })
        ),
        "valid remaining work must reach schedule time validation: {result:?}"
    );
    assert_eq!(
        get_task(&repository, task_id).unwrap().unwrap(),
        original_view
    );
    assert_eq!(
        task.get_persistent_mutation_revision().unwrap(),
        original_revision
    );
    assert_eq!(repository.save_count(), 0);
}
