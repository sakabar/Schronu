use super::*;

#[test]
fn repetition_pending_cli_uses_the_advanced_start_date() {
    let now = Local.with_ymd_and_hms(2026, 12, 7, 12, 0, 0).unwrap();
    let source = new_test_task_handle("recurrence source").unwrap();
    source.set_repetition_interval_days_opt(Some(7)).unwrap();
    source.set_days_in_advance(3).unwrap();
    source
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap()))
        .unwrap();
    source
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(23, 0, 0).unwrap()))
        .unwrap();
    let current = source.create_as_last_child(new_test_task_attr("current occurrence"));
    current
        .set_deadline_time_opt(Some(Local.with_ymd_and_hms(2026, 12, 7, 23, 0, 0).unwrap()))
        .unwrap();
    let mut repository = TestTaskRepository::new(source.clone(), now);
    let expected = Local.with_ymd_and_hms(2026, 12, 11, 7, 55, 0).unwrap();
    let mut availability = crate::test_support::TestFreeTimeManager::with_blocked_interval(
        24 * 60,
        Local.with_ymd_and_hms(2026, 12, 11, 6, 0, 0).unwrap(),
        expected,
    );
    let mut focus = Some(current.get_id().unwrap());
    let mut output = TestWriter::new();

    execute(
        &mut output,
        &mut repository,
        &mut availability,
        &mut focus,
        &now,
        "終 今",
    )
    .unwrap();

    assert_eq!(current.get_orig_status().unwrap(), Status::Done);
    assert_eq!(focus, None);
    let next = source.get_children().unwrap().pop().unwrap();
    assert_eq!(next.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(next.get_pending_until().unwrap(), expected);
    assert_eq!(
        next.get_start_time().unwrap(),
        Local.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap()
    );
    assert_eq!(
        next.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 12, 14, 23, 0, 0).unwrap())
    );
}

#[test]
fn repetition_pending_cli_date_defer_matches_generated_pending() {
    let at = |day, hour, minute, second| {
        Local
            .with_ymd_and_hms(2026, 12, day, hour, minute, second)
            .unwrap()
    };
    for (now, target_day, expected) in [
        (at(7, 12, 0, 0), 11, at(11, 7, 55, 0)),
        (at(7, 12, 0, 0), 7, at(7, 12, 0, 0)),
        (at(7, 12, 0, 0), 6, at(6, 6, 0, 1)),
        (at(8, 1, 0, 0), 7, at(8, 6, 0, 0)),
        (
            at(7, 12, 0, 0) + Duration::milliseconds(500),
            6,
            at(6, 6, 0, 1),
        ),
    ] {
        let source = new_test_task_handle("recurrence source").unwrap();
        source.set_repetition_interval_days_opt(Some(7)).unwrap();
        source
            .set_days_in_advance(i64::from(14 - target_day))
            .unwrap();
        source
            .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap()))
            .unwrap();
        source
            .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(23, 0, 0).unwrap()))
            .unwrap();
        let current = source.create_as_last_child(new_test_task_attr("current occurrence"));
        current
            .set_deadline_time_opt(Some(at(7, 23, 0, 0)))
            .unwrap();
        let mut repository = TestTaskRepository::new(source.clone(), now);
        let mut availability = crate::test_support::TestFreeTimeManager::with_blocked_interval(
            24 * 60,
            at(target_day, 6, 0, 0),
            at(target_day, 7, 55, 0),
        );
        let mut focus = Some(current.get_id().unwrap());
        let mut output = TestWriter::new();

        execute(
            &mut output,
            &mut repository,
            &mut availability,
            &mut focus,
            &now,
            "終 今",
        )
        .unwrap();
        let next = source.get_children().unwrap().pop().unwrap();
        let generated_pending = next.get_pending_until().unwrap();
        assert_eq!(generated_pending, expected);
        focus = Some(next.get_id().unwrap());

        execute(
            &mut output,
            &mut repository,
            &mut availability,
            &mut focus,
            &now,
            &format!("後 2026/12/{target_day:02}"),
        )
        .unwrap();

        assert_eq!(
            next.get_pending_until().unwrap(),
            generated_pending,
            "now={now}, target_day={target_day}"
        );
        assert_eq!(next.get_orig_status().unwrap(), Status::Pending);
        assert_eq!(focus, None);
    }
}

#[test]
fn completion_pending_cli_defers_parent_and_keeps_focus_behavior() {
    let now = Local.with_ymd_and_hms(2026, 12, 7, 12, 0, 0).unwrap();
    let parent = new_test_task_handle("completion parent").unwrap();
    let child = parent.create_as_last_child(new_test_task_attr("deferred child"));
    let until = now + Duration::days(2);
    child.set_pending_state(Status::Pending, until).unwrap();
    let mut repository = TestTaskRepository::new(parent.clone(), now);
    let mut availability = crate::test_support::TestFreeTimeManager::new(24 * 60);
    let mut focus = Some(child.get_id().unwrap());
    let mut output = TestWriter::new();

    execute(
        &mut output,
        &mut repository,
        &mut availability,
        &mut focus,
        &now,
        "終 今",
    )
    .unwrap();

    assert_eq!(parent.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(parent.get_pending_until().unwrap(), until);
    assert_eq!(child.get_orig_status().unwrap(), Status::Done);
    assert_eq!(child.get_pending_until().unwrap(), until);
    assert_eq!(focus, Some(parent.get_id().unwrap()));
}
