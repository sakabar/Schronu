use super::*;
use crate::test_support::{
    new_task_attr_at, new_task_handle_at, TestFreeTimeManager, TestTaskRepository,
};
use chrono::TimeZone;

fn at(day: u32, hour: u32, minute: u32, second: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2026, 12, day, hour, minute, second)
        .unwrap()
}

struct Fixture {
    source: TaskHandle,
    current: TaskHandle,
    repository: TestTaskRepository,
    now: DateTime<Local>,
}

impl Fixture {
    fn new(now: DateTime<Local>) -> Self {
        let source = new_task_handle_at("recurrence source", now).unwrap();
        source.set_repetition_interval_days_opt(Some(7)).unwrap();
        source.set_estimated_work_seconds(600).unwrap();
        source
            .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap()))
            .unwrap();
        source
            .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(23, 0, 0).unwrap()))
            .unwrap();
        let current = source.create_as_last_child(new_task_attr_at("current occurrence", now));
        current.set_estimated_work_seconds(600).unwrap();
        current
            .set_deadline_time_opt(Some(at(7, 23, 0, 0)))
            .unwrap();
        let repository = TestTaskRepository::new(vec![source.clone()], now);
        Self {
            source,
            current,
            repository,
            now,
        }
    }

    fn complete(
        &mut self,
        availability: &mut dyn FreeTimeManagerTrait,
        offset: i64,
    ) -> Result<CompleteTaskOutput, ApplicationError> {
        let mut next_id = Uuid::new_v4;
        complete_task(
            &mut self.repository,
            CompleteTaskInput {
                task_id: self.current.get_id().unwrap(),
                finished_at: self.now,
                additional_actual_work_seconds: 0,
                expected_actual_work_seconds: Some(0),
            },
            &mut TaskFactory::new(self.now, &mut next_id),
            availability,
            offset,
        )
    }

    fn next(&self) -> TaskHandle {
        self.source.get_children().unwrap().pop().unwrap()
    }
}

#[test]
fn repetition_pending_selects_the_first_free_time_before_the_template_start() {
    for minute in [0, 115] {
        let mut fixture = Fixture::new(at(7, 12, 0, 0));
        let expected = at(14, 6, 0, 0) + Duration::minutes(minute);
        let mut availability =
            TestFreeTimeManager::with_blocked_interval(24 * 60, at(14, 6, 0, 0), expected);

        fixture
            .complete(&mut availability, DEFAULT_END_OF_DAY_OFFSET_MINUTES)
            .unwrap();

        assert_eq!(fixture.current.get_orig_status().unwrap(), Status::Done);
        assert_eq!(fixture.next().get_orig_status().unwrap(), Status::Pending);
        assert_eq!(fixture.next().get_pending_until().unwrap(), expected);
        assert_eq!(fixture.next().get_start_time().unwrap(), at(14, 9, 0, 0));
        fixture
            .next()
            .sync_clock(expected + Duration::seconds(1))
            .unwrap();
        assert_eq!(fixture.next().get_status().unwrap(), Status::Pending);
    }
}

#[test]
fn repetition_pending_skips_fully_blocked_days_and_honors_the_daily_end() {
    for (blocked_until, offset) in [
        (at(12, 7, 30, 0), DEFAULT_END_OF_DAY_OFFSET_MINUTES),
        (at(11, 22, 0, 0), -120),
    ] {
        let mut fixture = Fixture::new(at(7, 12, 0, 0));
        fixture.source.set_days_in_advance(3).unwrap();
        let mut availability =
            TestFreeTimeManager::with_blocked_interval(24 * 60, at(11, 6, 0, 0), blocked_until);

        fixture.complete(&mut availability, offset).unwrap();

        let expected = if offset == -120 {
            at(12, 6, 0, 0)
        } else {
            blocked_until
        };
        assert_eq!(fixture.next().get_pending_until().unwrap(), expected);
        assert_eq!(fixture.next().get_start_time().unwrap(), at(11, 9, 0, 0));
    }
}

#[test]
fn repetition_pending_preserves_completion_and_generation_when_all_seven_days_are_blocked() {
    let mut fixture = Fixture::new(at(7, 12, 0, 0));
    let mut availability =
        TestFreeTimeManager::with_blocked_interval(24 * 60, at(14, 6, 0, 0), at(21, 6, 0, 0));

    let output = fixture
        .complete(&mut availability, DEFAULT_END_OF_DAY_OFFSET_MINUTES)
        .unwrap();

    assert_eq!(fixture.current.get_orig_status().unwrap(), Status::Done);
    assert_eq!(fixture.source.get_children().unwrap().len(), 2);
    assert_eq!(
        output.next_repetition_task_id,
        Some(fixture.next().get_id().unwrap())
    );
    assert_eq!(fixture.next().get_orig_status().unwrap(), Status::Todo);
    assert_eq!(
        fixture.next().get_pending_until().unwrap(),
        DateTime::<Local>::MIN_UTC
    );
}

#[test]
fn repetition_pending_searches_from_now_on_the_current_logical_date() {
    let mut fixture = Fixture::new(at(7, 12, 0, 0));
    fixture.source.set_days_in_advance(7).unwrap();
    let expected = at(7, 13, 15, 0);
    let mut availability =
        TestFreeTimeManager::with_blocked_interval(24 * 60, at(7, 12, 0, 0), expected);

    fixture
        .complete(&mut availability, DEFAULT_END_OF_DAY_OFFSET_MINUTES)
        .unwrap();

    assert_eq!(fixture.next().get_pending_until().unwrap(), expected);
    assert_eq!(fixture.next().get_start_time().unwrap(), at(7, 9, 0, 0));
}

#[test]
fn repetition_pending_matches_explicit_past_date_defer_without_searching_availability() {
    let mut fixture = Fixture::new(at(7, 12, 0, 0));
    fixture.source.set_days_in_advance(8).unwrap();
    let mut availability =
        TestFreeTimeManager::with_blocked_interval(0, at(6, 6, 0, 0), at(13, 6, 0, 0));

    fixture
        .complete(&mut availability, DEFAULT_END_OF_DAY_OFFSET_MINUTES)
        .unwrap();

    assert_eq!(fixture.next().get_orig_status().unwrap(), Status::Pending);
    assert_eq!(fixture.next().get_pending_until().unwrap(), at(6, 6, 0, 1));
    fixture.next().sync_clock(fixture.now).unwrap();
    assert_eq!(fixture.next().get_status().unwrap(), Status::Todo);
}

#[test]
fn repetition_pending_compares_dates_at_the_six_oclock_boundary() {
    for (now, expected) in [
        (at(7, 5, 59, 59), at(7, 5, 59, 59)),
        (at(7, 6, 0, 0), at(6, 6, 0, 1)),
    ] {
        let mut fixture = Fixture::new(now);
        fixture.source.set_days_in_advance(8).unwrap();

        fixture
            .complete(&mut TestFreeTimeManager::new(24 * 60), 360)
            .unwrap();

        assert_eq!(fixture.next().get_pending_until().unwrap(), expected);
    }
}

#[test]
fn repetition_pending_uses_the_previous_calendar_date_before_six() {
    let mut fixture = Fixture::new(at(7, 12, 0, 0));
    fixture
        .source
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(2, 0, 0).unwrap()))
        .unwrap();
    fixture
        .source
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(5, 0, 0).unwrap()))
        .unwrap();
    let expected = at(14, 7, 55, 0);
    let mut availability =
        TestFreeTimeManager::with_blocked_interval(24 * 60, at(14, 6, 0, 0), expected);

    fixture
        .complete(&mut availability, DEFAULT_END_OF_DAY_OFFSET_MINUTES)
        .unwrap();

    assert_eq!(fixture.next().get_start_time().unwrap(), at(15, 2, 0, 0));
    assert_eq!(fixture.next().get_pending_until().unwrap(), expected);
}

#[test]
fn repetition_pending_retains_the_existing_deadline_limit() {
    let mut fixture = Fixture::new(at(7, 12, 0, 0));
    let mut availability =
        TestFreeTimeManager::with_blocked_interval(24 * 60, at(14, 6, 0, 0), at(14, 23, 0, 0));

    fixture
        .complete(&mut availability, DEFAULT_END_OF_DAY_OFFSET_MINUTES)
        .unwrap();

    assert_eq!(
        fixture.next().get_pending_until().unwrap(),
        at(14, 22, 45, 0)
    );
    assert_eq!(fixture.next().get_orig_status().unwrap(), Status::Pending);
}

#[test]
fn repetition_pending_uses_the_completion_anchor_and_consumes_the_skipped_occurrence() {
    let mut fixture = Fixture::new(at(8, 12, 0, 0));
    fixture
        .source
        .set_repetition_anchor(RepetitionAnchor::Completion)
        .unwrap();
    fixture.source.set_occurrence_skip(None, true).unwrap();
    let expected = at(22, 8, 0, 0);
    let mut availability =
        TestFreeTimeManager::with_blocked_interval(24 * 60, at(22, 6, 0, 0), expected);

    fixture
        .complete(&mut availability, DEFAULT_END_OF_DAY_OFFSET_MINUTES)
        .unwrap();

    assert_eq!(fixture.next().get_pending_until().unwrap(), expected);
    assert_eq!(
        fixture.next().get_deadline_time_opt().unwrap(),
        Some(at(22, 23, 0, 0))
    );
    assert!(!fixture.source.skip_next_occurrence().unwrap());
}

#[test]
fn repetition_pending_search_errors_leave_completion_and_source_unchanged() {
    let mut fixture = Fixture::new(at(7, 12, 0, 0));
    let before = fixture.source.snapshot().unwrap();

    let result = fixture.complete(&mut TestFreeTimeManager::new(24 * 60), i64::MAX);

    assert!(matches!(
        result,
        Err(ApplicationError::LogicalDateEndOutOfRange { .. })
    ));
    assert_eq!(fixture.source.snapshot().unwrap(), before);
}

#[test]
fn repetition_pending_nonrecurring_completion_does_not_search_availability() {
    let mut fixture = Fixture::new(at(7, 12, 0, 0));
    fixture
        .source
        .set_repetition_interval_days_opt(None)
        .unwrap();

    let output = fixture
        .complete(&mut TestFreeTimeManager::new(24 * 60), i64::MAX)
        .unwrap();

    assert_eq!(output.next_repetition_task_id, None);
    assert_eq!(fixture.current.get_orig_status().unwrap(), Status::Done);
    assert_eq!(fixture.source.get_children().unwrap().len(), 1);
}
