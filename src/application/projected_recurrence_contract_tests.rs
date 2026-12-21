use super::{append_repeating_occurrence, fixed_now, task_with_schedule};
use crate::application::schedule_use_case::get_schedule;
use crate::entity::task::{RepetitionAnchor, TaskAttr, TaskHandle};
use crate::test_support::TestTaskRepository;
use chrono::{Duration, NaiveTime, Timelike};
use uuid::Uuid;

fn projection_trigger_fixture(fixed: bool, start_hour: u32) -> (TaskHandle, TaskHandle) {
    let now = fixed_now();
    let parent = task_with_schedule("repeating-source", now, 3600, 1);
    parent.set_repetition_interval_days_opt(Some(1)).unwrap();
    parent.set_days_in_advance(2).unwrap();
    parent.set_fixed_start(fixed).unwrap();
    parent.set_atomic(true).unwrap();
    parent
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(start_hour, 0, 0).unwrap()))
        .unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(23, 0, 0).unwrap()))
        .unwrap();
    let mut attr = TaskAttr::with_identity("materialization-trigger", Uuid::new_v4(), now);
    attr.set_start_time(now);
    attr.set_deadline_time_opt(Some(now.with_hour(23).unwrap()))
        .unwrap();
    attr.set_estimated_work_seconds(3 * 3600);
    let current = parent.create_as_last_child(attr);
    (parent, current)
}

#[test]
fn projected_repetitions_wait_for_the_trigger_and_each_preceding_occurrence() {
    for fixed in [false, true] {
        let now = fixed_now();
        let (parent, current) = projection_trigger_fixture(fixed, 12);
        let repository = TestTaskRepository::new(vec![parent], now);
        let schedule = get_schedule(&repository).unwrap();
        let mut previous_end = schedule
            .iter()
            .filter(|row| row.actual_task_id() == Some(current.get_id().unwrap()))
            .map(|row| row.scheduled_end)
            .max()
            .unwrap();
        let mut projected: Vec<_> = schedule.iter().filter(|row| row.is_projected()).collect();
        projected.sort_by_key(|row| row.task.deadline_time);
        for row in projected {
            assert!(
                row.scheduled_start >= previous_end,
                "fixed={fixed}: {:?} before {previous_end}",
                row.scheduled_start
            );
            assert!(row.scheduled_start >= row.task.start_time);
            previous_end = row.scheduled_end;
        }
        assert_eq!(repository.save_count(), 0);
    }
}

#[test]
fn projected_repetitions_preserve_later_start_and_existing_priority() {
    let now = fixed_now();
    let (parent, current) = projection_trigger_fixture(false, 18);
    parent.set_days_in_advance(1).unwrap();
    let competing = task_with_schedule("higher-priority", now.with_hour(18).unwrap(), 3600, 10);
    let repository = TestTaskRepository::new(vec![parent, competing.clone()], now);
    let schedule = get_schedule(&repository).unwrap();
    let first = schedule.iter().find(|row| row.is_projected()).unwrap();
    assert_eq!(first.scheduled_start, now.with_hour(19).unwrap());
    assert!(
        first.scheduled_start
            >= schedule
                .iter()
                .find(|row| row.actual_task_id() == Some(current.get_id().unwrap()))
                .unwrap()
                .scheduled_end
    );
    assert_eq!(
        schedule
            .iter()
            .find(|row| row.actual_task_id() == Some(competing.get_id().unwrap()))
            .unwrap()
            .scheduled_start,
        now.with_hour(18).unwrap()
    );
}

#[test]
fn projected_fixed_repetitions_keep_the_template_reservation_after_the_trigger() {
    for atomic in [false, true] {
        let now = fixed_now();
        let (parent, _) = projection_trigger_fixture(true, 18);
        parent.set_days_in_advance(1).unwrap();
        let competing =
            task_with_schedule("competing-work", now.with_hour(16).unwrap(), 6 * 3600, 100);
        competing.set_atomic(atomic).unwrap();
        let repository = TestTaskRepository::new(vec![parent, competing], now);
        let schedule = get_schedule(&repository).unwrap();
        let first = schedule.iter().find(|row| row.is_projected()).unwrap();
        assert_eq!(first.scheduled_start, now.with_hour(18).unwrap());
        assert_eq!(first.scheduled_end, now.with_hour(19).unwrap());
        assert!(schedule
            .iter()
            .filter(|row| !row.is_projected())
            .all(|row| row.scheduled_end <= first.scheduled_start
                || row.scheduled_start >= first.scheduled_end));
    }
}

#[test]
fn projected_fixed_repetitions_reserve_during_an_overlapping_actual_fixed_window() {
    let now = fixed_now();
    let (parent, current) = projection_trigger_fixture(true, 12);
    current.set_fixed_start(true).unwrap();
    let fixed = task_with_schedule(
        "overlapping-reservation",
        now.with_hour(14).unwrap(),
        4 * 3600,
        1,
    );
    fixed.set_fixed_start(true).unwrap();
    let repository = TestTaskRepository::new(vec![parent, fixed.clone()], now);
    let schedule = get_schedule(&repository).unwrap();
    let first = schedule.iter().find(|row| row.is_projected()).unwrap();
    assert_eq!(first.scheduled_start, now.with_hour(15).unwrap());
    let actual = schedule
        .iter()
        .find(|row| row.actual_task_id() == Some(fixed.get_id().unwrap()))
        .unwrap();
    assert_eq!(actual.scheduled_start, now.with_hour(14).unwrap());
    assert_eq!(actual.scheduled_end, now.with_hour(18).unwrap());
}

#[test]
fn projected_repetitions_reconnect_after_a_skipped_occurrence() {
    for (fixed, completion) in [(false, false), (true, false), (false, true), (true, true)] {
        let now = fixed_now();
        let (parent, _) = projection_trigger_fixture(fixed, 12);
        parent
            .set_repetition_anchor(if completion {
                RepetitionAnchor::Completion
            } else {
                RepetitionAnchor::Deadline
            })
            .unwrap();
        let skipped = (!completion).then_some(now.with_hour(23).unwrap() + Duration::days(1));
        parent.set_occurrence_skip(skipped, true).unwrap();
        let repository = TestTaskRepository::new(vec![parent], now);
        let schedule = get_schedule(&repository).unwrap();
        let first = schedule.iter().find(|row| row.is_projected()).unwrap();
        assert_eq!(
            first.task.deadline_time,
            Some(now.with_hour(23).unwrap() + Duration::days(2))
        );
        assert_eq!(first.scheduled_start, now.with_hour(15).unwrap());
    }
}

#[test]
fn projected_repetitions_use_the_existing_actual_occurrence_as_the_next_trigger() {
    for fixed in [false, true] {
        let now = fixed_now();
        let (parent, _) = projection_trigger_fixture(fixed, 12);
        let next = append_repeating_occurrence(
            &parent,
            now,
            now.with_hour(23).unwrap() + Duration::days(1),
        );
        next.set_start_time(now.with_hour(16).unwrap()).unwrap();
        next.set_estimated_work_seconds(3600).unwrap();
        let repository = TestTaskRepository::new(vec![parent], now);
        let schedule = get_schedule(&repository).unwrap();
        let first = schedule.iter().find(|row| row.is_projected()).unwrap();
        assert_eq!(first.scheduled_start, now.with_hour(17).unwrap());
    }
}
