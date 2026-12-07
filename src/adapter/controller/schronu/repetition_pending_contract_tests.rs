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
