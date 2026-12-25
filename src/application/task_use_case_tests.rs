use super::*;
use crate::application::interface::ProjectRegistrationError;
use crate::test_support::{TestFreeTimeManager, TestTaskRepository};
use chrono::TimeZone;
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

fn fixed_now() -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap()
}

#[test]
fn logical_date_errorは論理日用語で表示する() {
    let datetime = fixed_now();
    let date = datetime.date_naive();

    assert_eq!(
        ApplicationError::LogicalDateOutOfRange {
            operation: "logical_date",
            datetime,
        }
        .to_string(),
        format!("logical date operation logical_date is outside the supported range: {datetime}")
    );
    assert_eq!(
        ApplicationError::LogicalDateStartOutOfRange { date }.to_string(),
        format!("logical date start is outside the supported range: date={date}")
    );
    assert_eq!(
        ApplicationError::LogicalDateEndOutOfRange {
            date,
            end_of_day_offset_minutes: 30,
        }
        .to_string(),
        format!(
            "logical date end is outside the supported range: date={date}, end_of_day_offset_minutes=30"
        )
    );
}

fn create_task_with_fresh_factory(
    repository: &mut dyn TaskRepositoryTrait,
    input: CreateTaskInput,
) -> Result<Uuid, ApplicationError> {
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);
    create_task(repository, input, &mut factory)
}

fn breakdown_task_with_fresh_factory(
    repository: &mut dyn TaskRepositoryTrait,
    input: BreakdownTaskInput,
) -> Result<Vec<Uuid>, ApplicationError> {
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);
    breakdown_task(repository, input, &mut factory)
}

fn complete_task_with_fresh_factory(
    repository: &mut dyn TaskRepositoryTrait,
    input: CompleteTaskInput,
) -> Result<CompleteTaskOutput, ApplicationError> {
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);
    complete_task(
        repository,
        input,
        &mut factory,
        &mut TestFreeTimeManager::new(24 * 60),
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    )
}

#[test]
fn complete_work_sliceは今回の実績だけを完了子に移す() {
    let parent = crate::test_support::new_task_handle("作業単位").unwrap();
    parent.set_estimated_work_seconds(30 * 60).unwrap();
    parent.set_actual_work_seconds(5 * 60).unwrap();
    let parent_id = parent.get_id().unwrap();
    let finished_at = fixed_now();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], finished_at);
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(finished_at, &mut next_id);

    let child_id = complete_work_slice(
        &mut repository,
        CompleteWorkSliceInput {
            task_id: parent_id,
            finished_at,
            work_seconds: 15 * 60,
            expected_actual_work_seconds: Some(5 * 60),
            source_started_at: None,
        },
        &mut factory,
    )
    .unwrap();

    let child = parent.get_by_id(child_id).unwrap().unwrap();
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(parent.get_actual_work_seconds().unwrap(), 5 * 60);
    assert_eq!(child.get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(child.get_actual_work_seconds().unwrap(), 15 * 60);
    assert_eq!(child.get_status().unwrap(), Status::Done);
    assert_eq!(child.get_end_time_opt().unwrap(), Some(finished_at));
    assert_eq!(child.get_name().unwrap(), "作業単位-20260811-1200");
}

#[test]
fn complete_work_sliceは見積超過と既存実績超過を保持する() {
    let parent = crate::test_support::new_task_handle("作業単位").unwrap();
    parent.set_estimated_work_seconds(10 * 60).unwrap();
    parent.set_actual_work_seconds(25 * 60).unwrap();
    let parent_id = parent.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);
    let child_id = complete_work_slice(
        &mut repository,
        CompleteWorkSliceInput {
            task_id: parent_id,
            finished_at: fixed_now(),
            work_seconds: 15 * 60,
            expected_actual_work_seconds: Some(25 * 60),
            source_started_at: None,
        },
        &mut factory,
    )
    .unwrap();
    let child = parent.get_by_id(child_id).unwrap().unwrap();
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 0);
    assert_eq!(parent.get_actual_work_seconds().unwrap(), 25 * 60);
    assert_eq!(child.get_estimated_work_seconds().unwrap(), 10 * 60);
    assert_eq!(child.get_actual_work_seconds().unwrap(), 15 * 60);
}

#[test]
fn complete_work_sliceは無効な入力と実績競合で親を変更しない() {
    let parent = crate::test_support::new_task_handle("作業単位").unwrap();
    parent.set_estimated_work_seconds(30 * 60).unwrap();
    parent.set_actual_work_seconds(5 * 60).unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);
    for (work_seconds, expected) in [(0, Some(5 * 60)), (-1, None), (60, Some(0))] {
        assert!(complete_work_slice(
            &mut repository,
            CompleteWorkSliceInput {
                task_id: parent.get_id().unwrap(),
                finished_at: fixed_now(),
                work_seconds,
                expected_actual_work_seconds: expected,
                source_started_at: None,
            },
            &mut factory,
        )
        .is_err());
        assert_eq!(parent.get_estimated_work_seconds().unwrap(), 30 * 60);
        assert!(parent.get_children().unwrap().is_empty());
    }
}

#[test]
fn complete_work_sliceは繰り返しtask自身を拒否し同じ分の別sessionを許可する() {
    let repeating = crate::test_support::new_task_handle("定期作業").unwrap();
    repeating.set_repetition_interval_days_opt(Some(7)).unwrap();
    let mut repository = TestTaskRepository::new(vec![repeating.clone()], fixed_now());
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);
    assert!(complete_work_slice(
        &mut repository,
        CompleteWorkSliceInput {
            task_id: repeating.get_id().unwrap(),
            finished_at: fixed_now(),
            work_seconds: 60,
            expected_actual_work_seconds: None,
            source_started_at: None,
        },
        &mut factory,
    )
    .is_err());
    assert!(repeating.get_children().unwrap().is_empty());

    let parent = crate::test_support::new_task_handle("作業単位").unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    for offset in [60, 30] {
        complete_work_slice(
            &mut repository,
            CompleteWorkSliceInput {
                task_id: parent.get_id().unwrap(),
                finished_at: fixed_now(),
                work_seconds: 30,
                expected_actual_work_seconds: Some(0),
                source_started_at: Some(fixed_now() - Duration::seconds(offset)),
            },
            &mut factory,
        )
        .unwrap();
    }
    assert_eq!(parent.get_children().unwrap().len(), 2);
}

#[test]
fn add_actual_work_uuid指定で秒数を加算する() {
    let task = crate::test_support::new_task_handle("作業対象").unwrap();
    task.set_actual_work_seconds(61).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], fixed_now());

    let actual = add_actual_work(
        &mut repository,
        AddActualWorkInput {
            task_id,
            additional_actual_work_seconds: 60,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    assert_eq!(actual, 121);
    assert_eq!(task.get_actual_work_seconds().unwrap(), 121);
}

#[test]
fn add_actual_work_expectedが現在実績と一致する場合だけ加算する() {
    let task = crate::test_support::new_task_handle("作業対象").unwrap();
    task.set_actual_work_seconds(61).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], fixed_now());

    let actual = add_actual_work(
        &mut repository,
        AddActualWorkInput {
            task_id,
            additional_actual_work_seconds: 2,
            expected_actual_work_seconds: Some(61),
        },
    )
    .unwrap();

    assert_eq!(actual, 63);
    assert_eq!(task.get_actual_work_seconds().unwrap(), 63);
}

#[test]
fn add_actual_work_expected不一致ではtaskを変更しない() {
    let task = crate::test_support::new_task_handle("作業対象").unwrap();
    task.set_actual_work_seconds(61).unwrap();
    let task_id = task.get_id().unwrap();
    let original = task.snapshot().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], fixed_now());

    let actual = add_actual_work(
        &mut repository,
        AddActualWorkInput {
            task_id,
            additional_actual_work_seconds: 2,
            expected_actual_work_seconds: Some(60),
        },
    );

    assert_eq!(
        actual,
        Err(ApplicationError::ActualWorkConflict {
            task_id,
            expected_actual_work_seconds: 60,
            actual_work_seconds: 61,
        })
    );
    assert_eq!(task.snapshot().unwrap(), original);
}

#[test]
fn add_actual_work_未知_uuidではtyped_errorを返す() {
    let task = crate::test_support::new_task_handle("別task").unwrap();
    let unknown_id = Uuid::from_u128(77);
    let original = task.snapshot().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], fixed_now());

    let actual = add_actual_work(
        &mut repository,
        AddActualWorkInput {
            task_id: unknown_id,
            additional_actual_work_seconds: 1,
            expected_actual_work_seconds: None,
        },
    );

    assert_eq!(actual, Err(ApplicationError::TaskNotFound(unknown_id)));
    assert_eq!(task.snapshot().unwrap(), original);
}

#[test]
fn add_actual_work_完了済みtaskでは変更しない() {
    let task = crate::test_support::new_task_handle("完了済み").unwrap();
    task.set_actual_work_seconds(61).unwrap();
    task.set_orig_status(Status::Done).unwrap();
    let task_id = task.get_id().unwrap();
    let original = task.snapshot().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], fixed_now());

    let actual = add_actual_work(
        &mut repository,
        AddActualWorkInput {
            task_id,
            additional_actual_work_seconds: 1,
            expected_actual_work_seconds: None,
        },
    );

    assert_eq!(actual, Err(ApplicationError::TaskAlreadyCompleted(task_id)));
    assert_eq!(task.snapshot().unwrap(), original);
}

#[test]
fn complete_task_expected指定時は完了済みtaskの二重送信を拒否する() {
    let task = crate::test_support::new_task_handle("完了済み").unwrap();
    task.set_actual_work_seconds(300).unwrap();
    task.set_orig_status(Status::Done).unwrap();
    let task_id = task.get_id().unwrap();
    let before = task.snapshot().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], fixed_now());

    let error = complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: Some(300),
        },
    )
    .unwrap_err();

    assert!(matches!(error, ApplicationError::TaskAlreadyCompleted(id) if id == task_id));
    assert_eq!(task.snapshot().unwrap(), before);
}

#[test]
fn add_actual_work_負数とoverflowではtaskを変更しない() {
    for (initial, additional, expected_reason) in [
        (61, -1, "must not be negative"),
        (i64::MAX, 1, "actual work seconds overflow"),
    ] {
        let task = crate::test_support::new_task_handle("作業対象").unwrap();
        task.set_actual_work_seconds(initial).unwrap();
        let task_id = task.get_id().unwrap();
        let original = task.snapshot().unwrap();
        let mut repository = TestTaskRepository::new(vec![task.clone()], fixed_now());

        let actual = add_actual_work(
            &mut repository,
            AddActualWorkInput {
                task_id,
                additional_actual_work_seconds: additional,
                expected_actual_work_seconds: None,
            },
        );

        assert_eq!(
            actual,
            Err(ApplicationError::InvalidInput {
                field: "additional_actual_work_seconds",
                reason: expected_reason,
            })
        );
        assert_eq!(task.snapshot().unwrap(), original);
    }
}

fn next_child_after_finish(
    repetition_anchor: RepetitionAnchor,
    days_in_advance: i64,
    focused_start_time: DateTime<Local>,
    focused_deadline_time_opt: Option<DateTime<Local>>,
    finished_at: DateTime<Local>,
) -> TaskHandle {
    let parent_task = crate::test_support::new_task_handle("ルーチン").unwrap();
    parent_task
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    parent_task
        .set_repetition_anchor(repetition_anchor)
        .unwrap();
    parent_task.set_days_in_advance(days_in_advance).unwrap();
    parent_task
        .set_start_time(Local.with_ymd_and_hms(2026, 5, 10, 9, 30, 15).unwrap())
        .unwrap();
    parent_task
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(9, 30, 15).unwrap()))
        .unwrap();
    parent_task
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(23, 59, 59).unwrap()))
        .unwrap();

    let mut child_task_attr =
        TaskAttr::with_identity("ルーチン(5/16)", Uuid::new_v4(), finished_at);
    child_task_attr.set_start_time(focused_start_time);
    child_task_attr
        .set_deadline_time_opt(focused_deadline_time_opt)
        .unwrap();
    let child_task = parent_task.create_as_last_child(child_task_attr);

    let mut repository = TestTaskRepository::new(vec![parent_task.clone()], finished_at);
    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child_task.get_id().unwrap(),
            finished_at,
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    parent_task
        .get_children()
        .unwrap()
        .into_iter()
        .find(|task| task.get_status().unwrap() != Status::Done)
        .expect("next repetition child")
}

#[test]
fn get_task_親子関係を含むviewを返す() {
    let root = crate::test_support::new_task_handle("親").unwrap();
    root.set_priority(5).unwrap();
    root.set_project_category_opt(Some(ProjectCategory::Investment))
        .unwrap();
    let child = root.create_as_last_child(crate::test_support::new_task_attr("子"));
    let repository = TestTaskRepository::new(vec![root.clone()], fixed_now());

    let actual = get_task(&repository, child.get_id().unwrap())
        .unwrap()
        .unwrap();

    assert_eq!(actual.id, child.get_id().unwrap());
    assert_eq!(actual.root_id, root.get_id().unwrap());
    assert_eq!(actual.parent_id, Some(root.get_id().unwrap()));
    assert!(actual.child_ids.is_empty());
    assert_eq!(actual.name, "子");
    assert_eq!(actual.priority, 5);
    assert_eq!(actual.project_category, Some(ProjectCategory::Investment));
}

#[test]
fn get_task_task_viewの全属性を返す() {
    let now = fixed_now();
    let pending_until = Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap();
    let create_time = Local.with_ymd_and_hms(2026, 8, 1, 9, 0, 0).unwrap();
    let start_time = Local.with_ymd_and_hms(2026, 8, 10, 10, 0, 0).unwrap();
    let end_time = Local.with_ymd_and_hms(2026, 8, 11, 11, 0, 0).unwrap();
    let deadline_time = Local.with_ymd_and_hms(2026, 8, 20, 23, 59, 59).unwrap();
    let root = crate::test_support::new_task_handle("全属性").unwrap();
    root.set_orig_status(Status::Pending).unwrap();
    root.set_pending_until(pending_until).unwrap();
    root.set_priority(7).unwrap();
    root.set_create_time(create_time).unwrap();
    root.set_start_time(start_time).unwrap();
    root.set_end_time_opt(Some(end_time)).unwrap();
    root.set_estimated_work_seconds(1_800).unwrap();
    root.set_actual_work_seconds(900).unwrap();
    root.set_atomic(true).unwrap();
    root.set_is_on_other_side(true).unwrap();
    root.set_repetition_interval_days_opt(Some(7)).unwrap();
    root.set_repetition_start_time_opt(Some(start_time.time()))
        .unwrap();
    root.set_repetition_deadline_time_opt(Some(deadline_time.time()))
        .unwrap();
    root.set_repetition_anchor(RepetitionAnchor::Completion)
        .unwrap();
    root.set_days_in_advance(2).unwrap();
    root.set_project_category_opt(Some(ProjectCategory::Recovery))
        .unwrap();
    root.sync_clock(now).unwrap();
    let child = root.create_as_last_child(crate::test_support::new_task_attr("子"));
    let repository = TestTaskRepository::new(vec![root.clone()], now);

    let actual = get_task(&repository, root.get_id().unwrap())
        .unwrap()
        .unwrap();

    assert_eq!(actual.id, root.get_id().unwrap());
    assert_eq!(actual.root_id, root.get_id().unwrap());
    assert_eq!(actual.parent_id, None);
    assert_eq!(actual.child_ids, vec![child.get_id().unwrap()]);
    assert_eq!(actual.name, "全属性");
    assert_eq!(actual.status, Status::Pending);
    assert_eq!(actual.original_status, Status::Pending);
    assert!(actual.is_on_other_side);
    assert!(actual.atomic);
    assert_eq!(actual.pending_until, Some(pending_until));
    assert_eq!(actual.priority, 7);
    assert_eq!(actual.create_time, create_time);
    assert_eq!(actual.start_time, start_time);
    assert_eq!(actual.end_time, Some(end_time));
    assert_eq!(actual.deadline_time, None);
    assert_eq!(actual.estimated_work_seconds, 1_800);
    assert_eq!(actual.actual_work_seconds, 900);
    assert_eq!(actual.repetition_interval_days, Some(7));
    assert_eq!(actual.repetition_start_time, Some(start_time.time()));
    assert_eq!(actual.repetition_deadline_time, Some(deadline_time.time()));
    assert_eq!(actual.repetition_anchor, RepetitionAnchor::Completion);
    assert_eq!(actual.days_in_advance, 2);
    assert_eq!(actual.project_category, Some(ProjectCategory::Recovery));
}

#[test]
fn get_task_未知uuidはnoneを返す() {
    let repository = TestTaskRepository::new(vec![], fixed_now());
    assert_eq!(get_task(&repository, Uuid::new_v4()), Ok(None));
}

#[test]
fn get_task_pendingでなければpending_untilはnoneを返す() {
    let task = crate::test_support::new_task_handle("未延期").unwrap();
    let repository = TestTaskRepository::new(vec![task.clone()], fixed_now());

    let actual = get_task(&repository, task.get_id().unwrap())
        .unwrap()
        .unwrap();

    assert_eq!(actual.original_status, Status::Todo);
    assert_eq!(actual.pending_until, None);
}

#[test]
fn get_focus_最高優先度leafのviewを返す() {
    let root = crate::test_support::new_task_handle("親").unwrap();
    let child = root.create_as_last_child(crate::test_support::new_task_attr("子"));
    let mut repository = TestTaskRepository::new(vec![root], fixed_now());
    repository.set_highest_priority_leaf_task_id(Some(child.get_id().unwrap()));

    assert_eq!(
        get_focus(&mut repository).unwrap().unwrap().id,
        child.get_id().unwrap()
    );
}

#[test]
fn get_focus_候補がなければnoneを返す() {
    let mut repository = TestTaskRepository::new(vec![], fixed_now());

    assert_eq!(get_focus(&mut repository), Ok(None));
}

#[test]
fn get_focus_選択されたtaskが取得できなければnoneを返す() {
    let mut repository = TestTaskRepository::new(vec![], fixed_now());
    repository.set_highest_priority_leaf_task_id(Some(Uuid::new_v4()));

    assert_eq!(get_focus(&mut repository), Ok(None));
}

#[test]
fn create_repetitionは無効な生成idで何も追加しない() {
    let now = fixed_now();
    let root = crate::test_support::new_task_handle_at("作成先", now).unwrap();
    let before = root.snapshot().unwrap();
    let revision = root.get_persistent_mutation_revision().unwrap();
    let repository = TestTaskRepository::new(vec![root.clone()], now);
    let duplicate_id = Uuid::from_u128(42);
    for (id, error) in [
        (
            duplicate_id,
            ProjectRegistrationError::DuplicateTaskId(duplicate_id),
        ),
        (
            Uuid::nil(),
            ProjectRegistrationError::NilTaskId {
                task_path: "定期作業".to_string(),
            },
        ),
    ] {
        let mut next_id = || id;
        let mut factory = TaskFactory::new(now, &mut next_id);
        assert_eq!(
            create_repetition(
                &repository,
                CreateRepetitionInput {
                    parent_id: root.get_id().unwrap(),
                    name: "定期作業".to_string(),
                    estimated_work_seconds: 15 * 60,
                    interval_days: 2,
                    start_time: None,
                    deadline_time: None,
                },
                &mut factory
            ),
            Err(ApplicationError::ProjectRegistration(error))
        );
        assert_eq!(root.snapshot().unwrap(), before);
        assert_eq!(root.get_persistent_mutation_revision().unwrap(), revision);
    }
}

#[test]
fn create_task_属性を設定してsaveしない() {
    let pending_until = Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap();
    let mut repository = TestTaskRepository::new(vec![], fixed_now());

    let task_id = create_task_with_fresh_factory(
        &mut repository,
        CreateTaskInput {
            name: "新規".to_string(),
            estimated_work_seconds: Some(30 * 60),
            pending_until: Some(pending_until),
        },
    )
    .unwrap();

    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_name().unwrap(), "新規");
    assert_eq!(task.get_priority().unwrap(), 5);
    assert_eq!(task.get_estimated_work_seconds().unwrap(), 30 * 60);
    assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(task.get_pending_until().unwrap(), pending_until);
    assert_eq!(repository.save_count(), 0);
}

#[test]
fn create_task_operationで固定したidと時刻を使う() {
    let now = fixed_now();
    let expected_id = Uuid::parse_str("00000000-0000-0000-0000-000000000101").unwrap();
    let mut next_id = || expected_id;
    let mut factory = TaskFactory::new(now, &mut next_id);
    let mut repository = TestTaskRepository::new(vec![], now);

    let actual_id = create_task(
        &mut repository,
        CreateTaskInput {
            name: "新規".to_string(),
            estimated_work_seconds: None,
            pending_until: None,
        },
        &mut factory,
    )
    .unwrap();

    let task = repository.get_by_id(actual_id).unwrap().unwrap();
    assert_eq!(actual_id, expected_id);
    assert_eq!(task.get_create_time().unwrap(), now);
    assert_eq!(task.get_start_time().unwrap(), now);
}

#[test]
fn create_task_空の名前を拒否して変更しない() {
    let mut repository = TestTaskRepository::new(vec![], fixed_now());

    let actual = create_task_with_fresh_factory(
        &mut repository,
        CreateTaskInput {
            name: String::new(),
            estimated_work_seconds: None,
            pending_until: None,
        },
    );

    assert!(matches!(
        actual,
        Err(ApplicationError::InvalidInput { field: "name", .. })
    ));
    assert!(repository.projects().is_empty());
}

#[test]
fn create_task_project登録errorを情報を落とさず返して変更しない() {
    let duplicate_id = Uuid::from_u128(0x2121);
    let mut repository = TestTaskRepository::new(vec![], fixed_now());
    repository.set_registration_error(ProjectRegistrationError::DuplicateTaskId(duplicate_id));

    let actual = create_task_with_fresh_factory(
        &mut repository,
        CreateTaskInput {
            name: "重複project".to_string(),
            estimated_work_seconds: None,
            pending_until: None,
        },
    );

    assert_eq!(
        actual,
        Err(ApplicationError::ProjectRegistration(
            ProjectRegistrationError::DuplicateTaskId(duplicate_id)
        ))
    );
    assert!(repository.projects().is_empty());
}

#[test]
fn create_task_空白名と整数名を拒否して変更しない() {
    for name in [
        "   ",
        "123",
        "  -123  ",
        "+123",
        "999999999999999999999999999999999999999999",
    ] {
        let mut repository = TestTaskRepository::new(vec![], fixed_now());

        let actual = create_task_with_fresh_factory(
            &mut repository,
            CreateTaskInput {
                name: name.to_string(),
                estimated_work_seconds: None,
                pending_until: None,
            },
        );

        assert!(matches!(
            actual,
            Err(ApplicationError::InvalidInput { field: "name", .. })
        ));
        assert!(repository.projects().is_empty());
    }
}

#[test]
fn create_task_負の見積もりを拒否して変更しない() {
    let mut repository = TestTaskRepository::new(vec![], fixed_now());

    let actual = create_task_with_fresh_factory(
        &mut repository,
        CreateTaskInput {
            name: "負の見積もり".to_string(),
            estimated_work_seconds: Some(-1),
            pending_until: None,
        },
    );

    assert!(matches!(
        actual,
        Err(ApplicationError::InvalidInput {
            field: "estimated_work_seconds",
            ..
        })
    ));
    assert!(repository.projects().is_empty());
}

#[test]
fn breakdown_task_入力順に直列化して締切を継承する() {
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let deadline = Local.with_ymd_and_hms(2026, 8, 20, 23, 59, 59).unwrap();
    parent.set_deadline_time_opt(Some(deadline)).unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());

    let task_ids = breakdown_task_with_fresh_factory(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: vec![
                "段階一".to_string(),
                "段階二".to_string(),
                "段階三".to_string(),
            ],
            pending_until: None,
        },
    )
    .unwrap();

    assert_eq!(task_ids.len(), 3);
    let mut current = parent;
    for (expected_name, expected_id) in ["段階一", "段階二", "段階三"].into_iter().zip(task_ids)
    {
        let children = current.get_children().unwrap();
        assert_eq!(children.len(), 1);
        let child = children[0].clone();
        assert_eq!(child.get_name().unwrap(), expected_name);
        assert_eq!(child.get_id().unwrap(), expected_id);
        assert_eq!(child.get_deadline_time_opt().unwrap(), Some(deadline));
        current = child;
    }
    assert!(current.get_children().unwrap().is_empty());
}

#[test]
fn breakdown_task_operationで固定したid列と時刻を使う() {
    let now = fixed_now();
    let expected_ids = [
        Uuid::parse_str("00000000-0000-0000-0000-000000000201").unwrap(),
        Uuid::parse_str("00000000-0000-0000-0000-000000000202").unwrap(),
    ];
    let mut ids = expected_ids.into_iter();
    let mut next_id = || {
        ids.next()
            .expect("task id should be consumed once per child")
    };
    let mut factory = TaskFactory::new(now, &mut next_id);
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], now);

    let actual_ids = breakdown_task(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: vec!["一".to_string(), "二".to_string()],
            pending_until: None,
        },
        &mut factory,
    )
    .unwrap();

    assert_eq!(actual_ids, expected_ids);
    let first = parent.get_children().unwrap().remove(0);
    let second = first.get_children().unwrap().remove(0);
    for (child, expected_id) in [first, second].into_iter().zip(expected_ids) {
        assert_eq!(child.get_id().unwrap(), expected_id);
        assert_eq!(child.get_create_time().unwrap(), now);
        assert_eq!(child.get_start_time().unwrap(), now);
    }
}

#[test]
fn breakdown_task_既存taskと生成uuidが衝突する場合は変更しない() {
    let now = fixed_now();
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let existing = crate::test_support::new_task_handle("既存").unwrap();
    let duplicate_id = existing.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone(), existing], now);
    let mut next_id = || duplicate_id;
    let mut factory = TaskFactory::new(now, &mut next_id);

    let actual = breakdown_task(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: vec!["子".to_string()],
            pending_until: None,
        },
        &mut factory,
    );

    assert_eq!(
        actual,
        Err(ApplicationError::ProjectRegistration(
            ProjectRegistrationError::DuplicateTaskId(duplicate_id)
        ))
    );
    assert!(parent.get_children().unwrap().is_empty());
}

#[test]
fn breakdown_task_batch内で生成uuidが衝突する場合は変更しない() {
    let now = fixed_now();
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let duplicate_id = Uuid::parse_str("00000000-0000-0000-0000-000000000203").unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], now);
    let mut next_id = || duplicate_id;
    let mut factory = TaskFactory::new(now, &mut next_id);

    let actual = breakdown_task(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: vec!["一".to_string(), "二".to_string()],
            pending_until: None,
        },
        &mut factory,
    );

    assert_eq!(
        actual,
        Err(ApplicationError::ProjectRegistration(
            ProjectRegistrationError::DuplicateTaskId(duplicate_id)
        ))
    );
    assert!(parent.get_children().unwrap().is_empty());
}

#[test]
fn breakdown_task_全ての段階を指定時刻までpendingにする() {
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let pending_until = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());

    let task_ids = breakdown_task_with_fresh_factory(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: vec!["一".to_string(), "二".to_string()],
            pending_until: Some(pending_until),
        },
    )
    .unwrap();

    assert_eq!(task_ids.len(), 2);
    let first = parent.get_children().unwrap().remove(0);
    let second = first.get_children().unwrap().remove(0);
    for task in [first, second] {
        assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
        assert_eq!(task.get_pending_until().unwrap(), pending_until);
    }
}

#[test]
fn breakdown_task_64件を超える入力では変更しない() {
    let parent = crate::test_support::new_task_handle("対象").unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let input = BreakdownTaskInput {
        parent_id: parent.get_id().unwrap(),
        names: (0..65).map(|index| format!("段階{index}")).collect(),
        pending_until: None,
    };

    assert_eq!(
        breakdown_task_with_fresh_factory(&mut repository, input),
        Err(ApplicationError::InvalidInput {
            field: "names",
            reason: "must contain at most 64 names",
        })
    );
    assert!(parent.get_children().unwrap().is_empty());
}

#[test]
fn breakdown_task_継承締切の計算不能では作成前に止める() {
    let parent = crate::test_support::new_task_handle("対象").unwrap();
    parent.set_estimated_work_seconds(0).unwrap();
    let deadline: DateTime<Local> = DateTime::<Local>::MIN_UTC.into();
    parent
        .set_deadline_time_opt(Some(deadline + chrono::Duration::minutes(70)))
        .unwrap();
    let revision = parent.get_persistent_mutation_revision().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());

    let result = breakdown_task_with_fresh_factory(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: vec!["段階A".into(), "段階B".into()],
            pending_until: None,
        },
    );

    assert!(matches!(
        result,
        Err(ApplicationError::TaskTree(
            TaskTreeError::DeadlineCalculation {
                field: "deadline_time",
                ..
            }
        ))
    ));
    assert!(parent.get_children().unwrap().is_empty());
    assert_eq!(parent.get_persistent_mutation_revision().unwrap(), revision);
}

#[test]
fn breakdown_task_64件の入力を受け付ける() {
    let parent = crate::test_support::new_task_handle("対象").unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let task_ids = breakdown_task_with_fresh_factory(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: (0..64).map(|index| format!("段階{index}")).collect(),
            pending_until: None,
        },
    )
    .unwrap();

    assert_eq!(task_ids.len(), 64);
    let mut current = parent;
    for task_id in task_ids {
        let children = current.get_children().unwrap();
        assert_eq!(children.len(), 1);
        current = children[0].clone();
        assert_eq!(current.get_id().unwrap(), task_id);
    }
    assert!(current.get_children().unwrap().is_empty());
}

#[test]
fn breakdown_task_予定と完了は末端から親へ進む() {
    let parent = crate::test_support::new_task_handle("対象").unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let task_ids = breakdown_task_with_fresh_factory(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: vec!["段階A".into(), "段階B".into(), "段階C".into()],
            pending_until: None,
        },
    )
    .unwrap();
    let schedule = crate::application::schedule_use_case::get_schedule(&repository).unwrap();
    let position = |task_id| {
        schedule
            .iter()
            .position(|entry| entry.actual_task_id() == Some(task_id))
            .unwrap()
    };
    assert!(position(task_ids[2]) < position(task_ids[1]));
    assert!(position(task_ids[1]) < position(task_ids[0]));

    let finish = |repository: &mut TestTaskRepository, task_id| {
        complete_task_with_fresh_factory(
            repository,
            CompleteTaskInput {
                task_id,
                finished_at: fixed_now(),
                additional_actual_work_seconds: 0,
                expected_actual_work_seconds: None,
            },
        )
    };
    assert!(matches!(
        finish(&mut repository, task_ids[0]),
        Err(ApplicationError::HasUndoneChildren(_))
    ));
    assert!(matches!(
        finish(&mut repository, task_ids[1]),
        Err(ApplicationError::HasUndoneChildren(_))
    ));
    for task_id in task_ids.into_iter().rev() {
        finish(&mut repository, task_id).unwrap();
    }
}

#[test]
fn breakdown_task_数値名を含む場合は変更しない() {
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());

    let actual = breakdown_task_with_fresh_factory(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: vec!["子".to_string(), "10".to_string()],
            pending_until: None,
        },
    );

    assert!(matches!(actual, Err(ApplicationError::InvalidInput { .. })));
    assert!(parent.get_children().unwrap().is_empty());
}

#[test]
fn breakdown_task_空の名前一覧を拒否して変更しない() {
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());

    let actual = breakdown_task_with_fresh_factory(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: vec![],
            pending_until: None,
        },
    );

    assert!(matches!(
        actual,
        Err(ApplicationError::InvalidInput { field: "names", .. })
    ));
    assert!(parent.get_children().unwrap().is_empty());
}

#[test]
fn breakdown_task_空白名を含む場合は変更しない() {
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());

    let actual = breakdown_task_with_fresh_factory(
        &mut repository,
        BreakdownTaskInput {
            parent_id: parent.get_id().unwrap(),
            names: vec!["子".to_string(), "   ".to_string()],
            pending_until: None,
        },
    );

    assert!(matches!(actual, Err(ApplicationError::InvalidInput { .. })));
    assert!(parent.get_children().unwrap().is_empty());
}

#[test]
fn defer_task_絶対時刻までpendingにする() {
    let task = crate::test_support::new_task_handle("延期").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());
    let pending_until = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 1).unwrap();

    defer_task(&mut repository, task_id, pending_until).unwrap();

    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(task.get_pending_until().unwrap(), pending_until);
}

#[test]
fn defer_task_by_policy_通常taskは指定時刻までpendingにする() {
    let task = crate::test_support::new_task_handle("通常延期").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], fixed_now());
    let pending_until = Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap();

    defer_task_by_policy(&mut repository, task_id, pending_until).unwrap();

    assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(task.get_pending_until().unwrap(), pending_until);
}

#[test]
fn find_defer_timeは表示日と現在日の遅い方の翌日から探す() {
    let mut free_time = TestFreeTimeManager::new(24 * 60);
    for (selected_day, expected_day) in [(15, 16), (10, 12)] {
        let candidate = find_defer_time_for_selected_date(
            fixed_now(),
            NaiveDate::from_ymd_opt(2026, 8, selected_day).unwrap(),
            &mut free_time,
            DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        )
        .unwrap();
        assert_eq!(
            candidate,
            Some(
                Local
                    .with_ymd_and_hms(2026, 8, expected_day, 6, 0, 0)
                    .unwrap()
            )
        );
    }
}

#[test]
fn 日付指定の当日延期は保存精度でも操作時刻より前にならない() {
    let now = fixed_now() + Duration::milliseconds(500);
    let task = crate::test_support::new_task_handle_at("date defer target", now).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], now);
    let pending_until = defer_task_on_date(
        &mut repository,
        task_id,
        now.date_naive(),
        &mut TestFreeTimeManager::new(24 * 60),
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();
    assert_eq!(pending_until, fixed_now() + Duration::seconds(1));
    assert_eq!(task.get_pending_until().unwrap(), pending_until);
}

#[test]
fn plan_defer_taskは期限余裕とルーチン性でmodeを分類する() {
    let normal = crate::test_support::new_task_handle("期限内").unwrap();
    normal
        .set_deadline_time_opt(Some(Local.with_ymd_and_hms(2026, 8, 12, 6, 20, 0).unwrap()))
        .unwrap();
    normal.set_estimated_work_seconds(15 * 60).unwrap();

    let limited = crate::test_support::new_task_handle("期限制限").unwrap();
    limited
        .set_deadline_time_opt(Some(
            Local.with_ymd_and_hms(2026, 8, 12, 6, 19, 59).unwrap(),
        ))
        .unwrap();
    limited.set_estimated_work_seconds(15 * 60).unwrap();

    let (routine, routine_repository) = routine_task_for_defer_policy(
        fixed_now(),
        Local.with_ymd_and_hms(2026, 8, 12, 6, 19, 59).unwrap(),
    );
    routine.set_estimated_work_seconds(15 * 60).unwrap();

    let requested = Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap();
    let repository = TestTaskRepository::new(vec![normal.clone(), limited.clone()], fixed_now());
    let mut free_time = TestFreeTimeManager::new(24 * 60);
    assert_eq!(
        plan_defer_task(
            &repository,
            normal.get_id().unwrap(),
            requested,
            &mut free_time
        )
        .unwrap()
        .unwrap()
        .mode,
        DeferMode::Normal
    );
    let limited_plan = plan_defer_task(
        &repository,
        limited.get_id().unwrap(),
        requested,
        &mut free_time,
    )
    .unwrap()
    .unwrap();
    assert_eq!(limited_plan.mode, DeferMode::DeadlineLimited);
    assert_eq!(
        limited_plan.effective_pending_until,
        Some(Local.with_ymd_and_hms(2026, 8, 12, 5, 59, 59).unwrap())
    );
    let routine_plan = plan_defer_task(
        &routine_repository,
        routine.get_id().unwrap(),
        requested,
        &mut free_time,
    )
    .unwrap()
    .unwrap();
    assert_eq!(routine_plan.mode, DeferMode::RoutinePeriod);
    assert_eq!(routine_plan.repetition_interval_days, Some(7));
}

#[test]
fn execute_defer_task_planはmode変更時にtaskを変更しない() {
    let task = crate::test_support::new_task_handle("条件変更").unwrap();
    task.set_estimated_work_seconds(15 * 60).unwrap();
    task.set_deadline_time_opt(Some(
        Local.with_ymd_and_hms(2026, 8, 12, 6, 19, 59).unwrap(),
    ))
    .unwrap();
    let task_id = task.get_id().unwrap();
    let original_pending_until = task.get_pending_until().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], fixed_now());

    let expected_plan = DeferTaskPlan {
        mode: DeferMode::Normal,
        requested_pending_until: Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap(),
        effective_pending_until: None,
        repetition_interval_days: None,
    };
    assert_eq!(
        execute_defer_task_plan(
            &mut repository,
            task_id,
            Some(expected_plan.requested_pending_until),
            &expected_plan,
            &mut TestFreeTimeManager::new(24 * 60),
        ),
        Err(ApplicationError::DeferPlanChanged {
            expected: DeferMode::Normal,
            actual: Some(DeferMode::DeadlineLimited),
        })
    );
    assert_eq!(task.get_orig_status().unwrap(), Status::Todo);
    assert_eq!(task.get_pending_until().unwrap(), original_pending_until);
}

#[test]
fn execute_defer_task_planは同じmodeでも延期先変更時にtaskを変更しない() {
    let task = crate::test_support::new_task_handle("延期先変更").unwrap();
    let task_id = task.get_id().unwrap();
    let original_pending_until = task.get_pending_until().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], fixed_now());
    let stale_plan = DeferTaskPlan {
        mode: DeferMode::Normal,
        requested_pending_until: Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap(),
        effective_pending_until: None,
        repetition_interval_days: None,
    };

    assert_eq!(
        execute_defer_task_plan(
            &mut repository,
            task_id,
            Some(Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap()),
            &stale_plan,
            &mut TestFreeTimeManager::new(24 * 60),
        ),
        Err(ApplicationError::DeferPlanChanged {
            expected: DeferMode::Normal,
            actual: Some(DeferMode::Normal),
        })
    );
    assert_eq!(task.get_orig_status().unwrap(), Status::Todo);
    assert_eq!(task.get_pending_until().unwrap(), original_pending_until);
}

#[test]
fn execute_defer_task_planは余裕不足のルーチンを次周期へ送る() {
    let original_deadline = Local.with_ymd_and_hms(2026, 8, 12, 6, 19, 59).unwrap();
    let (task, mut repository) = routine_task_for_defer_policy(fixed_now(), original_deadline);
    task.set_estimated_work_seconds(15 * 60).unwrap();

    let requested = Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap();
    let mut free_time = TestFreeTimeManager::new(24 * 60);
    let expected_plan = plan_defer_task(
        &repository,
        task.get_id().unwrap(),
        requested,
        &mut free_time,
    )
    .unwrap()
    .unwrap();
    execute_defer_task_plan(
        &mut repository,
        task.get_id().unwrap(),
        Some(requested),
        &expected_plan,
        &mut free_time,
    )
    .unwrap();

    assert_eq!(
        task.get_deadline_time_opt().unwrap(),
        Some(original_deadline + Duration::days(7))
    );
    assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
    let start_time = task.get_start_time().unwrap();
    assert_eq!(
        task.get_pending_until().unwrap(),
        try_logical_date_start(try_logical_date(start_time).unwrap()).unwrap()
    );
    assert_eq!(task.first_available_time().unwrap(), start_time);
}

fn routine_task_for_defer_policy(
    now: DateTime<Local>,
    deadline: DateTime<Local>,
) -> (TaskHandle, TestTaskRepository) {
    let parent = crate::test_support::new_task_handle("ルーチン").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(deadline.time()))
        .unwrap();
    let start = deadline - Duration::days(1);
    parent
        .set_repetition_start_time_opt(Some(start.time()))
        .unwrap();
    let mut child_attr = crate::test_support::new_task_attr("ルーチン延期");
    child_attr.set_deadline_time_opt(Some(deadline)).unwrap();
    child_attr.set_start_time(start);
    let child = parent.create_as_last_child(child_attr);
    let repository = TestTaskRepository::new(vec![parent], now);
    (child, repository)
}

#[test]
fn 次周期延期は日次終端後の締切上限ちょうどの空きを使い締切優先も維持する() {
    let start = Local.with_ymd_and_hms(2026, 8, 10, 23, 0, 0).unwrap();
    let deadline = Local.with_ymd_and_hms(2026, 8, 11, 2, 0, 0).unwrap();
    let next_start = start + Duration::days(7);
    let next_deadline = deadline + Duration::days(7);
    let limit = next_deadline - Duration::minutes(20);
    let parent = crate::test_support::new_task_handle("routine template").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent
        .set_repetition_start_time_opt(Some(start.time()))
        .unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(deadline.time()))
        .unwrap();
    let mut attr = crate::test_support::new_task_attr_at("routine occurrence", fixed_now());
    attr.set_start_time(start);
    attr.set_deadline_time_opt(Some(deadline)).unwrap();
    attr.set_estimated_work_seconds(15 * 60);
    let task = parent.create_as_last_child(attr);
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent], fixed_now());

    let before = task.snapshot().unwrap();
    let revision = task.get_persistent_mutation_revision().unwrap();
    let mut blocked =
        TestFreeTimeManager::with_blocked_interval(0, next_start, limit + Duration::minutes(1));
    assert!(matches!(
        defer_routine_task_at_first_available(&mut repository, task_id, &mut blocked),
        Err(ApplicationError::InvalidInput {
            field: "busy_time_slot",
            ..
        })
    ));
    assert_eq!(task.snapshot().unwrap(), before);
    assert_eq!(task.get_persistent_mutation_revision().unwrap(), revision);

    let mut free_at_limit = TestFreeTimeManager::with_blocked_interval(0, next_start, limit);
    defer_routine_task_at_first_available(&mut repository, task_id, &mut free_at_limit).unwrap();
    assert_eq!(task.get_start_time().unwrap(), next_start);
    assert_eq!(task.get_deadline_time_opt().unwrap(), Some(next_deadline));
    assert_eq!(task.get_pending_until().unwrap(), limit);
    assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(task.get_status().unwrap(), Status::Pending);

    task.sync_clock(next_deadline - Duration::hours(1)).unwrap();
    assert_eq!(task.get_status().unwrap(), Status::Todo);
    assert_eq!(task.get_pending_until().unwrap(), limit);
}

#[test]
fn defer_task_by_policy_未来の〆切を持つルーチンtaskは次の論理日までpendingにする() {
    let original_deadline = Local.with_ymd_and_hms(2026, 8, 13, 10, 0, 0).unwrap();
    let (child, mut repository) = routine_task_for_defer_policy(fixed_now(), original_deadline);
    let child_id = child.get_id().unwrap();
    let original_start = child.get_start_time().unwrap();
    let pending_until = Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap();

    defer_task_by_policy(&mut repository, child_id, pending_until).unwrap();

    assert_eq!(
        child.get_deadline_time_opt().unwrap(),
        Some(original_deadline)
    );
    assert_eq!(child.get_start_time().unwrap(), original_start);
    assert_eq!(child.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(child.get_pending_until().unwrap(), pending_until);
}

#[test]
fn defer_task_by_policy_現在の論理日が〆切日のルーチンtaskは次周期へ送る() {
    let original_deadline = Local.with_ymd_and_hms(2026, 8, 11, 18, 0, 0).unwrap();
    let (child, mut repository) = routine_task_for_defer_policy(fixed_now(), original_deadline);
    let child_id = child.get_id().unwrap();
    let original_start = child.get_start_time().unwrap();

    defer_task_by_policy(
        &mut repository,
        child_id,
        Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap(),
    )
    .unwrap();

    assert_eq!(
        child.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 8, 18, 18, 0, 0).unwrap())
    );
    assert_eq!(
        child.get_start_time().unwrap(),
        original_start + Duration::days(7)
    );
    assert_eq!(child.get_orig_status().unwrap(), Status::Todo);
}

#[test]
fn defer_task_by_policy_06時境界で未来日延期から次周期延期へ切り替える() {
    let deadline = Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap();
    let before_boundary = Local.with_ymd_and_hms(2026, 8, 12, 5, 59, 0).unwrap();
    let (before_child, mut before_repository) =
        routine_task_for_defer_policy(before_boundary, deadline);
    defer_task_by_policy(
        &mut before_repository,
        before_child.get_id().unwrap(),
        deadline,
    )
    .unwrap();
    assert_eq!(
        before_child.get_deadline_time_opt().unwrap(),
        Some(deadline)
    );

    let at_boundary = Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap();
    let (at_child, mut at_repository) = routine_task_for_defer_policy(at_boundary, deadline);
    defer_task_by_policy(
        &mut at_repository,
        at_child.get_id().unwrap(),
        Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap(),
    )
    .unwrap();
    assert_eq!(
        at_child.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 8, 19, 6, 0, 0).unwrap())
    );
}

#[test]
fn defer_routine_task_親deadlineの有無に応じて次周期へ延期する() {
    let orig_deadline = Local.with_ymd_and_hms(2026, 8, 13, 10, 0, 0).unwrap();
    let orig_start = Local.with_ymd_and_hms(2026, 8, 10, 9, 0, 0).unwrap();
    let expected_start = Local.with_ymd_and_hms(2026, 8, 17, 9, 0, 0).unwrap();

    for (parent_deadline, expected_deadline) in [
        (
            Some(Local.with_ymd_and_hms(2026, 8, 20, 18, 0, 0).unwrap()),
            Local.with_ymd_and_hms(2026, 8, 20, 18, 0, 0).unwrap(),
        ),
        (None, Local.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap()),
    ] {
        let parent = crate::test_support::new_task_handle("ルーチン").unwrap();
        parent.set_repetition_interval_days_opt(Some(7)).unwrap();
        parent
            .set_repetition_deadline_time_opt(Some(
                parent_deadline
                    .map(|deadline| deadline.time())
                    .unwrap_or_else(|| orig_deadline.time()),
            ))
            .unwrap();
        parent
            .set_repetition_start_time_opt(Some(orig_start.time()))
            .unwrap();
        if parent_deadline.is_none() {
            parent
                .set_repetition_deadline_time_opt(Some(orig_deadline.time()))
                .unwrap();
        }
        let mut child_attr = crate::test_support::new_task_attr("延期対象");
        child_attr
            .set_deadline_time_opt(Some(orig_deadline))
            .unwrap();
        child_attr.set_start_time(orig_start);
        child_attr.set_orig_status(Status::Pending);
        child_attr.set_pending_until(fixed_now() + Duration::hours(2));
        let child = parent.create_as_last_child(child_attr);
        let child_id = child.get_id().unwrap();
        let pending_until = child.get_pending_until().unwrap();
        let mut repository = TestTaskRepository::new(vec![parent], fixed_now());

        defer_routine_task(&mut repository, child_id).unwrap();

        assert_eq!(
            child.get_deadline_time_opt().unwrap(),
            Some(expected_deadline)
        );
        assert_eq!(child.get_start_time().unwrap(), expected_start);
        assert_eq!(child.get_orig_status().unwrap(), Status::Todo);
        assert_eq!(child.get_pending_until().unwrap(), pending_until);
    }
}

#[test]
fn defer_routine_task_未知taskを区別して変更しない() {
    let task_id = Uuid::new_v4();
    let mut repository = TestTaskRepository::new(vec![], fixed_now());

    assert_eq!(
        defer_routine_task(&mut repository, task_id),
        Err(ApplicationError::TaskNotFound(task_id))
    );
}

#[test]
fn defer_routine_task_対象条件を満たさなければ理由を区別して変更しない() {
    let deadline = Local.with_ymd_and_hms(2026, 8, 13, 10, 0, 0).unwrap();
    let cases = [
        (false, true, true, "task must have a deadline"),
        (true, false, false, "task must have a parent"),
        (
            true,
            true,
            false,
            "parent task must have a repetition interval",
        ),
    ];

    for (has_deadline, has_parent, has_interval, reason) in cases {
        let task = crate::test_support::new_task_handle("対象").unwrap();
        if has_deadline {
            task.set_deadline_time_opt(Some(deadline)).unwrap();
        }
        let (root, observed) = if has_parent {
            let parent = crate::test_support::new_task_handle("親").unwrap();
            if has_interval {
                parent.set_repetition_interval_days_opt(Some(7)).unwrap();
            }
            let child = parent.create_as_last_child(task.snapshot().unwrap().attr().clone());
            (parent, child)
        } else {
            (task.clone(), task)
        };
        let task_id = observed.get_id().unwrap();
        let snapshot = observed.snapshot().unwrap();
        let revision = observed.get_persistent_mutation_revision().unwrap();
        let mut repository = TestTaskRepository::new(vec![root], fixed_now());

        assert_eq!(
            defer_routine_task(&mut repository, task_id),
            Err(ApplicationError::InvalidInput {
                field: "task_id",
                reason,
            })
        );
        assert_eq!(observed.snapshot().unwrap(), snapshot);
        assert_eq!(
            observed.get_persistent_mutation_revision().unwrap(),
            revision
        );
    }
}

#[test]
fn defer_routine_task_日時計算不能なら変更しない() {
    let orig_deadline = DateTime::<Local>::from_naive_utc_and_offset(
        NaiveDate::MAX.and_hms_opt(6, 0, 0).unwrap(),
        chrono::FixedOffset::east_opt(0).unwrap(),
    );
    let parent = crate::test_support::new_task_handle("ルーチン").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(orig_deadline.time()))
        .unwrap();
    let mut child_attr = crate::test_support::new_task_attr("延期対象");
    child_attr
        .set_deadline_time_opt(Some(orig_deadline))
        .unwrap();
    let child = parent.create_as_last_child(child_attr);
    let child_id = child.get_id().unwrap();
    let snapshot = child.snapshot().unwrap();
    let revision = child.get_persistent_mutation_revision().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent], fixed_now());

    assert_eq!(
        defer_routine_task(&mut repository, child_id),
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "defer_routine_deadline",
            datetime: orig_deadline,
        })
    );
    assert_eq!(child.snapshot().unwrap(), snapshot);
    assert_eq!(child.get_persistent_mutation_revision().unwrap(), revision);
}

#[test]
fn defer_routine_task_deadline伝搬失敗でも変更しない() {
    let deadline = Local.with_ymd_and_hms(2026, 8, 13, 10, 0, 0).unwrap();
    let start = Local.with_ymd_and_hms(2026, 8, 13, 9, 0, 0).unwrap();
    let parent = crate::test_support::new_task_handle("defer source").unwrap();
    parent.set_start_time(start).unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(deadline.time()))
        .unwrap();
    let mut child_attr = crate::test_support::new_task_attr("defer occurrence");
    child_attr.set_start_time(start);
    child_attr.set_deadline_time_opt(Some(deadline)).unwrap();
    let child = parent.create_as_last_child(child_attr);
    let descendant =
        child.create_as_last_child(crate::test_support::new_task_attr("borrowed descendant"));
    let child_id = child.get_id().unwrap();
    let snapshot = child.snapshot().unwrap();
    let revision = child.get_persistent_mutation_revision().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent], fixed_now());

    let actual = descendant
        .with_exclusive_data_borrow_for_test(|| defer_routine_task(&mut repository, child_id));

    assert_eq!(
        actual,
        Err(ApplicationError::TaskTree(TaskTreeError::Borrow))
    );
    assert_eq!(child.snapshot().unwrap(), snapshot);
    assert_eq!(child.get_persistent_mutation_revision().unwrap(), revision);
}

#[test]
fn defer_routine_task_完了済みtaskもdeadlineを更新してtodoへ戻す() {
    let deadline = Local.with_ymd_and_hms(2026, 8, 13, 10, 0, 0).unwrap();
    let start = Local.with_ymd_and_hms(2026, 8, 13, 9, 0, 0).unwrap();
    let parent = crate::test_support::new_task_handle("defer source").unwrap();
    parent.set_start_time(start).unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(deadline.time()))
        .unwrap();
    let mut child_attr = crate::test_support::new_task_attr("completed occurrence");
    child_attr.set_start_time(start);
    child_attr.set_deadline_time_opt(Some(deadline)).unwrap();
    child_attr.set_orig_status(Status::Done);
    let child = parent.create_as_last_child(child_attr);
    let child_id = child.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent], fixed_now());

    defer_routine_task(&mut repository, child_id).unwrap();

    assert_eq!(
        child.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap())
    );
    assert_eq!(child.get_orig_status().unwrap(), Status::Todo);
}

#[test]
fn complete_task_未完了の子があれば変更しない() {
    let task = crate::test_support::new_task_handle("親").unwrap();
    task.create_as_last_child(crate::test_support::new_task_attr("未完了"));
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());

    let actual = complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 120,
            expected_actual_work_seconds: None,
        },
    );

    assert_eq!(actual, Err(ApplicationError::HasUndoneChildren(task_id)));
    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_status().unwrap(), Status::Todo);
    assert_eq!(task.get_actual_work_seconds().unwrap(), 0);
}

#[test]
fn complete_task_inherits_parent_pending_until_without_changing_child_pending() {
    let unset = DateTime::<Local>::MIN_UTC.into();
    let now = fixed_now();
    for (child_until, parent_until, expected) in [
        (now + Duration::days(2), unset, now + Duration::days(2)),
        (
            now + Duration::days(2),
            now + Duration::days(1),
            now + Duration::days(2),
        ),
        (
            now + Duration::days(2),
            now + Duration::days(3),
            now + Duration::days(3),
        ),
        (
            now + Duration::days(2),
            now + Duration::days(2),
            now + Duration::days(2),
        ),
        (now - Duration::days(1), unset, now - Duration::days(1)),
    ] {
        for repeating in [false, true] {
            let parent = crate::test_support::new_task_handle("completion parent").unwrap();
            parent.set_pending_until(parent_until).unwrap();
            if repeating {
                parent.set_repetition_interval_days_opt(Some(7)).unwrap();
            }
            let mut child_attr = crate::test_support::new_task_attr("completion child");
            child_attr.set_pending_until(child_until);
            child_attr.set_orig_status(Status::Pending);
            let child = parent.create_as_last_child(child_attr);
            let mut repository = TestTaskRepository::new(vec![parent.clone()], now);
            let output = complete_task_with_fresh_factory(
                &mut repository,
                CompleteTaskInput {
                    task_id: child.get_id().unwrap(),
                    finished_at: now,
                    additional_actual_work_seconds: 0,
                    expected_actual_work_seconds: None,
                },
            )
            .unwrap();
            assert_eq!(parent.get_pending_until().unwrap(), expected);
            assert_eq!(parent.get_orig_status().unwrap(), Status::Pending);
            assert_eq!(child.get_pending_until().unwrap(), child_until);
            assert_eq!(child.get_orig_status().unwrap(), Status::Done);
            assert_eq!(
                output.next_focus_task_id,
                (!repeating).then(|| parent.get_id().unwrap())
            );
            assert_eq!(output.next_repetition_task_id.is_some(), repeating);
        }
    }
}

#[test]
fn complete_task_parent_borrow_failure_leaves_completion_unchanged() {
    let root = crate::test_support::new_task_handle("completion root").unwrap();
    let parent = root.create_as_last_child(crate::test_support::new_task_attr("completion parent"));
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("deferred child"));
    child
        .set_pending_until(fixed_now() + Duration::days(2))
        .unwrap();
    let before = root.snapshot().unwrap();
    let revision = root.get_persistent_mutation_revision().unwrap();
    let mut repository = TestTaskRepository::new(vec![root.clone()], fixed_now());
    let result = parent.with_shared_data_borrow_for_test(|| {
        complete_task_with_fresh_factory(
            &mut repository,
            CompleteTaskInput {
                task_id: child.get_id().unwrap(),
                finished_at: fixed_now(),
                additional_actual_work_seconds: 60,
                expected_actual_work_seconds: None,
            },
        )
    });
    assert_eq!(
        result,
        Err(ApplicationError::TaskTree(TaskTreeError::Borrow))
    );
    assert_eq!(root.snapshot().unwrap(), before);
    assert_eq!(root.get_persistent_mutation_revision().unwrap(), revision);
}

#[test]
fn complete_task_unset_child_pending_keeps_parent_attributes() {
    let parent = crate::test_support::new_task_handle("completion parent").unwrap();
    parent
        .set_pending_state(Status::Pending, fixed_now() + Duration::days(3))
        .unwrap();
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("completion child"));
    let before = parent.get_attr().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child.get_id().unwrap(),
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();
    assert_eq!(parent.get_attr().unwrap(), before);
}

#[test]
fn complete_task_parent_pending_respects_deadline_limit() {
    let now = fixed_now();
    let parent = crate::test_support::new_task_handle("deadline parent").unwrap();
    let deadline = now + Duration::days(1);
    parent.set_deadline_time_opt(Some(deadline)).unwrap();
    let mut child_attr = crate::test_support::new_task_attr("deferred child");
    child_attr.set_pending_until(now + Duration::days(2));
    let child = parent.create_as_last_child(child_attr);
    let mut repository = TestTaskRepository::new(vec![parent.clone()], now);
    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child.get_id().unwrap(),
            finished_at: now,
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();
    let expected = LogicalDateTimePolicy::new(DEFAULT_END_OF_DAY_OFFSET_MINUTES)
        .deadline_pending_limit(deadline, parent.get_estimated_work_seconds().unwrap());
    assert_eq!(parent.get_pending_until().unwrap(), expected);
    assert_eq!(parent.get_orig_status().unwrap(), Status::Pending);
}

#[test]
fn complete_task_実績を加算して完了する() {
    let task = crate::test_support::new_task_handle("完了").unwrap();
    task.set_actual_work_seconds(60).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());

    let output = complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 120,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_status().unwrap(), Status::Done);
    assert_eq!(task.get_end_time_opt().unwrap(), Some(fixed_now()));
    assert_eq!(task.get_actual_work_seconds().unwrap(), 180);
    assert_eq!(output.next_focus_task_id, None);
    assert_eq!(output.next_repetition_task_id, None);
}

#[test]
fn complete_task_expected実績が一致すれば加算して完了する() {
    let task = crate::test_support::new_task_handle("完了").unwrap();
    task.set_actual_work_seconds(60).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());

    let output = complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 120,
            expected_actual_work_seconds: Some(60),
        },
    )
    .unwrap();

    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_status().unwrap(), Status::Done);
    assert_eq!(task.get_end_time_opt().unwrap(), Some(fixed_now()));
    assert_eq!(task.get_actual_work_seconds().unwrap(), 180);
    assert_eq!(output.next_focus_task_id, None);
    assert_eq!(output.next_repetition_task_id, None);
}

#[test]
fn complete_task_expected実績が不一致なら反復taskを準備せず何も変更しない() {
    let parent = crate::test_support::new_task_handle("ルーチン").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();
    let task = parent.create_as_last_child(crate::test_support::new_task_attr("今回"));
    task.set_actual_work_seconds(60).unwrap();
    let task_id = task.get_id().unwrap();
    let parent_before = parent.snapshot().unwrap();
    let task_before = task.snapshot().unwrap();
    let children_before = parent
        .get_children()
        .unwrap()
        .into_iter()
        .map(|child| child.get_id().unwrap())
        .collect::<Vec<_>>();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let id_call_count = Cell::new(0);
    let mut next_id = || {
        id_call_count.set(id_call_count.get() + 1);
        Uuid::from_u128(0x104)
    };
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);

    let actual = complete_task(
        &mut repository,
        CompleteTaskInput {
            task_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 120,
            expected_actual_work_seconds: Some(59),
        },
        &mut factory,
        &mut TestFreeTimeManager::new(24 * 60),
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    );

    assert_eq!(
        actual,
        Err(ApplicationError::ActualWorkConflict {
            task_id,
            expected_actual_work_seconds: 59,
            actual_work_seconds: 60,
        })
    );
    assert_eq!(id_call_count.get(), 0);
    assert_eq!(parent.snapshot().unwrap(), parent_before);
    assert_eq!(task.snapshot().unwrap(), task_before);
    assert_eq!(task.get_status().unwrap(), Status::Todo);
    assert_eq!(task.get_end_time_opt().unwrap(), None);
    assert_eq!(task.get_actual_work_seconds().unwrap(), 60);
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 600);
    assert_eq!(
        parent
            .get_children()
            .unwrap()
            .into_iter()
            .map(|child| child.get_id().unwrap())
            .collect::<Vec<_>>(),
        children_before
    );
}

#[test]
fn complete_task_expected実績なしは従来どおり加算して完了する() {
    let task = crate::test_support::new_task_handle("完了").unwrap();
    task.set_actual_work_seconds(60).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());

    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 120,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_status().unwrap(), Status::Done);
    assert_eq!(task.get_end_time_opt().unwrap(), Some(fixed_now()));
    assert_eq!(task.get_actual_work_seconds().unwrap(), 180);
}

#[test]
fn complete_task_反復なしではtask_factoryのidを消費しない() {
    let task = crate::test_support::new_task_handle("単発").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());
    let id_call_count = Cell::new(0);
    let mut next_id = || {
        id_call_count.set(id_call_count.get() + 1);
        Uuid::from_u128(0x101)
    };
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);

    complete_task(
        &mut repository,
        CompleteTaskInput {
            task_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
        &mut factory,
        &mut TestFreeTimeManager::new(24 * 60),
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();

    assert_eq!(id_call_count.get(), 0);
}

#[test]
fn create_next_repetition_taskは構造化errorを返せるresultを維持する() {
    let task = crate::test_support::new_task_handle("単発").unwrap();
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);

    let actual: Result<Option<Uuid>, ApplicationError> =
        create_next_repetition_task(&task, fixed_now(), &mut factory);

    assert_eq!(actual, Ok(None));
}

#[test]
fn create_next_repetition_taskは現在taskの完了と次回task生成をまとめて反映する() {
    let parent = crate::test_support::new_task_handle("ルーチン").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();
    let task = parent.create_as_last_child(crate::test_support::new_task_attr("今回"));
    task.set_actual_work_seconds(300).unwrap();
    let expected_id = Uuid::from_u128(0x2904);
    let mut next_id = || expected_id;
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);
    let revision_before = parent.get_persistent_mutation_revision().unwrap();

    let actual = create_next_repetition_task(&task, fixed_now(), &mut factory);

    assert_eq!(actual, Ok(Some(expected_id)));
    assert_eq!(task.get_status().unwrap(), Status::Done);
    assert_eq!(task.get_end_time_opt().unwrap(), Some(fixed_now()));
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 525);
    assert!(parent.get_by_id(expected_id).unwrap().is_some());
    assert_eq!(
        parent.get_persistent_mutation_revision().unwrap(),
        revision_before.wrapping_add(1)
    );
}

#[test]
fn complete_task_反復anchorの次論理日計算不能をerrorにして変更しない() {
    let occurrence_anchor = DateTime::<Local>::from_naive_utc_and_offset(
        NaiveDate::MAX.and_hms_opt(6, 0, 0).unwrap(),
        chrono::FixedOffset::east_opt(0).unwrap(),
    );
    let parent =
        TaskHandle::with_identity("ルーチン", Uuid::from_u128(0x201), fixed_now()).unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();
    let mut child_attr = TaskAttr::with_identity("今回", Uuid::from_u128(0x202), fixed_now());
    child_attr
        .set_deadline_time_opt(Some(occurrence_anchor))
        .unwrap();
    child_attr.set_actual_work_seconds(120);
    let child = parent.create_as_last_child(child_attr);
    let child_id = child.get_id().unwrap();
    let child_status_before = child.get_status().unwrap();
    let child_actual_before = child.get_actual_work_seconds().unwrap();
    let child_end_before = child.get_end_time_opt().unwrap();
    let child_revision_before = child.get_persistent_mutation_revision().unwrap();
    let parent_estimate_before = parent.get_estimated_work_seconds().unwrap();
    let parent_revision_before = parent.get_persistent_mutation_revision().unwrap();
    let child_ids_before = parent
        .get_children()
        .unwrap()
        .into_iter()
        .map(|task| task.get_id().unwrap())
        .collect::<Vec<_>>();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    repository.set_highest_priority_leaf_task_id(Some(child_id));
    let focus_before = repository.highest_priority_leaf_task_id();
    let id_call_count = Cell::new(0);
    let mut next_id = || {
        id_call_count.set(id_call_count.get() + 1);
        Uuid::from_u128(0x203)
    };
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);

    let actual = catch_unwind(AssertUnwindSafe(|| {
        complete_task(
            &mut repository,
            CompleteTaskInput {
                task_id: child_id,
                finished_at: fixed_now(),
                additional_actual_work_seconds: 60,
                expected_actual_work_seconds: None,
            },
            &mut factory,
            &mut TestFreeTimeManager::new(24 * 60),
            DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        )
    }));

    let actual = actual.expect("complete_task must return an error instead of panicking");
    assert_eq!(
        actual,
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "repetition_occurrence_date",
            datetime: occurrence_anchor,
        })
    );
    assert_eq!(child.get_status().unwrap(), child_status_before);
    assert_eq!(
        child.get_actual_work_seconds().unwrap(),
        child_actual_before
    );
    assert_eq!(child.get_end_time_opt().unwrap(), child_end_before);
    assert_eq!(
        child.get_persistent_mutation_revision().unwrap(),
        child_revision_before
    );
    assert_eq!(
        parent.get_estimated_work_seconds().unwrap(),
        parent_estimate_before
    );
    assert_eq!(
        parent.get_persistent_mutation_revision().unwrap(),
        parent_revision_before
    );
    assert_eq!(
        parent
            .get_children()
            .unwrap()
            .into_iter()
            .map(|task| task.get_id().unwrap())
            .collect::<Vec<_>>(),
        child_ids_before
    );
    assert_eq!(repository.highest_priority_leaf_task_id(), focus_before);
    assert_eq!(id_call_count.get(), 0);
}

#[test]
fn complete_task_反復見積補正のoverflowをerrorにして変更しない() {
    let parent =
        TaskHandle::with_identity("ルーチン", Uuid::from_u128(0x211), fixed_now()).unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent.set_estimated_work_seconds(0).unwrap();
    let child = parent.create_as_last_child(TaskAttr::with_identity(
        "今回",
        Uuid::from_u128(0x212),
        fixed_now(),
    ));
    let child_id = child.get_id().unwrap();
    let child_status_before = child.get_status().unwrap();
    let child_actual_before = child.get_actual_work_seconds().unwrap();
    let child_end_before = child.get_end_time_opt().unwrap();
    let child_revision_before = child.get_persistent_mutation_revision().unwrap();
    let parent_estimate_before = parent.get_estimated_work_seconds().unwrap();
    let parent_revision_before = parent.get_persistent_mutation_revision().unwrap();
    let child_ids_before = parent
        .get_children()
        .unwrap()
        .into_iter()
        .map(|task| task.get_id().unwrap())
        .collect::<Vec<_>>();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let id_call_count = Cell::new(0);
    let mut next_id = || {
        id_call_count.set(id_call_count.get() + 1);
        Uuid::from_u128(0x213)
    };
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);

    let actual = catch_unwind(AssertUnwindSafe(|| {
        complete_task(
            &mut repository,
            CompleteTaskInput {
                task_id: child_id,
                finished_at: fixed_now(),
                additional_actual_work_seconds: i64::MAX,
                expected_actual_work_seconds: None,
            },
            &mut factory,
            &mut TestFreeTimeManager::new(24 * 60),
            DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        )
    }));

    let actual = actual.expect("complete_task must return an error instead of panicking");
    assert_eq!(
        actual,
        Err(ApplicationError::InvalidInput {
            field: "estimated_work_seconds",
            reason: "repetition estimate adjustment overflow",
        })
    );
    assert_eq!(child.get_status().unwrap(), child_status_before);
    assert_eq!(
        child.get_actual_work_seconds().unwrap(),
        child_actual_before
    );
    assert_eq!(child.get_end_time_opt().unwrap(), child_end_before);
    assert_eq!(
        child.get_persistent_mutation_revision().unwrap(),
        child_revision_before
    );
    assert_eq!(
        parent.get_estimated_work_seconds().unwrap(),
        parent_estimate_before
    );
    assert_eq!(
        parent.get_persistent_mutation_revision().unwrap(),
        parent_revision_before
    );
    assert_eq!(
        parent
            .get_children()
            .unwrap()
            .into_iter()
            .map(|task| task.get_id().unwrap())
            .collect::<Vec<_>>(),
        child_ids_before
    );
    assert_eq!(id_call_count.get(), 0);
}

#[test]
fn complete_task_focus先読み失敗でtaskと反復親を変更しない() {
    let parent =
        TaskHandle::with_identity("ルーチン", Uuid::from_u128(0x221), fixed_now()).unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();
    let mut child_attr = TaskAttr::with_identity("今回", Uuid::from_u128(0x222), fixed_now());
    child_attr.set_actual_work_seconds(120);
    let child = parent.create_as_last_child(child_attr);
    let mut sibling_attr = TaskAttr::with_identity("完了済み", Uuid::from_u128(0x223), fixed_now());
    sibling_attr.set_orig_status(Status::Done);
    let sibling = parent.create_as_last_child(sibling_attr);
    let child_id = child.get_id().unwrap();
    let child_status_before = child.get_status().unwrap();
    let child_actual_before = child.get_actual_work_seconds().unwrap();
    let child_end_before = child.get_end_time_opt().unwrap();
    let child_revision_before = child.get_persistent_mutation_revision().unwrap();
    let parent_estimate_before = parent.get_estimated_work_seconds().unwrap();
    let parent_revision_before = parent.get_persistent_mutation_revision().unwrap();
    let child_ids_before = parent
        .get_children()
        .unwrap()
        .into_iter()
        .map(|task| task.get_id().unwrap())
        .collect::<Vec<_>>();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let id_call_count = Cell::new(0);
    let mut next_id = || {
        id_call_count.set(id_call_count.get() + 1);
        Uuid::from_u128(0x224)
    };
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);

    let actual = sibling.with_exclusive_data_borrow_for_test(|| {
        complete_task(
            &mut repository,
            CompleteTaskInput {
                task_id: child_id,
                finished_at: fixed_now(),
                additional_actual_work_seconds: 60,
                expected_actual_work_seconds: None,
            },
            &mut factory,
            &mut TestFreeTimeManager::new(24 * 60),
            DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        )
    });

    assert_eq!(
        actual,
        Err(ApplicationError::TaskTree(TaskTreeError::Borrow))
    );
    assert_eq!(child.get_status().unwrap(), child_status_before);
    assert_eq!(
        child.get_actual_work_seconds().unwrap(),
        child_actual_before
    );
    assert_eq!(child.get_end_time_opt().unwrap(), child_end_before);
    assert_eq!(
        child.get_persistent_mutation_revision().unwrap(),
        child_revision_before
    );
    assert_eq!(
        parent.get_estimated_work_seconds().unwrap(),
        parent_estimate_before
    );
    assert_eq!(
        parent.get_persistent_mutation_revision().unwrap(),
        parent_revision_before
    );
    assert_eq!(
        parent
            .get_children()
            .unwrap()
            .into_iter()
            .map(|task| task.get_id().unwrap())
            .collect::<Vec<_>>(),
        child_ids_before
    );
    assert_eq!(id_call_count.get(), 0);
}

#[test]
fn complete_task_対象以外のsiblingが全てdoneならparentを次focusにする() {
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("対象"));
    let mut sibling_attr = crate::test_support::new_task_attr("完了済み");
    sibling_attr.set_orig_status(Status::Done);
    parent.create_as_last_child(sibling_attr);
    let parent_id = parent.get_id().unwrap();
    let child_id = child.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent], fixed_now());

    let output = complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    assert_eq!(output.next_focus_task_id, Some(parent_id));
}

#[test]
fn complete_task_唯一の反復子から次回taskを生成したらfocusを返さない() {
    let parent = crate::test_support::new_task_handle("ルーチン").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("今回"));
    let child_id = child.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let expected_next_id = Uuid::from_u128(0x232);
    let mut next_id = || expected_next_id;
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);
    assert_eq!(
        parent
            .get_children()
            .unwrap()
            .into_iter()
            .filter(|task| task.get_status().unwrap() != Status::Done)
            .count(),
        1
    );

    let output = complete_task(
        &mut repository,
        CompleteTaskInput {
            task_id: child_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
        &mut factory,
        &mut TestFreeTimeManager::new(24 * 60),
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();

    assert_eq!(output.next_focus_task_id, None);
    assert_eq!(output.next_repetition_task_id, Some(expected_next_id));
    let children = parent.get_children().unwrap();
    assert_eq!(children.len(), 2);
    assert_eq!(child.get_status().unwrap(), Status::Done);
    assert_eq!(
        children
            .into_iter()
            .filter(|task| task.get_status().unwrap() != Status::Done)
            .count(),
        1
    );
}

#[test]
fn complete_task_todoのsiblingがあれば次focusを返さない() {
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("対象"));
    parent.create_as_last_child(crate::test_support::new_task_attr("未完了"));
    let child_id = child.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent], fixed_now());

    let output = complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    assert_eq!(output.next_focus_task_id, None);
}

#[test]
fn complete_task_同一uuidのtodo_siblingを対象taskと誤認しない() {
    let parent = crate::test_support::new_task_handle("親").unwrap();
    let duplicate_id = Uuid::from_u128(0x231);
    let child =
        parent.create_as_last_child(TaskAttr::with_identity("対象", duplicate_id, fixed_now()));
    parent.create_as_last_child(TaskAttr::with_identity("未完了", duplicate_id, fixed_now()));
    let mut repository = TestTaskRepository::new(vec![parent], fixed_now());

    let output = complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child.get_id().unwrap(),
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    assert_eq!(output.next_focus_task_id, None);
}

#[test]
fn complete_task_繰り返しtaskを生成して見積もりを補正する() {
    let parent = crate::test_support::new_task_handle("ルーチン").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("今回"));
    child.set_actual_work_seconds(1000).unwrap();
    let child_id = child.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());

    let before_completion = Local::now();
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(Local::now(), &mut next_id);
    let output = complete_task(
        &mut repository,
        CompleteTaskInput {
            task_id: child_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
        &mut factory,
        &mut TestFreeTimeManager::new(24 * 60),
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();
    let after_completion = Local::now();

    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 900);
    assert!(output.next_repetition_task_id.is_some());
    assert_eq!(parent.get_children().unwrap().len(), 2);
    let next_task = repository
        .get_by_id(output.next_repetition_task_id.unwrap())
        .unwrap()
        .unwrap();
    let create_time = next_task.get_create_time().unwrap();
    assert!(before_completion <= create_time);
    assert!(create_time <= after_completion);
}

#[test]
fn complete_task_繰り返しtaskはsubtreeのみなし実績で見積もりを補正する() {
    let parent = crate::test_support::new_task_handle("月次報告書").unwrap();
    parent.set_repetition_interval_days_opt(Some(30)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();

    let mut occurrence_attr = crate::test_support::new_task_attr("今回");
    occurrence_attr.set_estimated_work_seconds(120);
    let occurrence = parent.create_as_last_child(occurrence_attr);

    let mut measured_child_attr = crate::test_support::new_task_attr("計測済み");
    measured_child_attr.set_estimated_work_seconds(200);
    measured_child_attr.set_actual_work_seconds(100);
    measured_child_attr.set_orig_status(Status::Done);
    let measured_child = occurrence.create_as_last_child(measured_child_attr);

    let mut unmeasured_child_attr = crate::test_support::new_task_attr("計測漏れ");
    unmeasured_child_attr.set_estimated_work_seconds(300);
    unmeasured_child_attr.set_orig_status(Status::Done);
    let unmeasured_child = occurrence.create_as_last_child(unmeasured_child_attr);

    let mut unmeasured_grandchild_attr = crate::test_support::new_task_attr("孫の計測漏れ");
    unmeasured_grandchild_attr.set_estimated_work_seconds(40);
    unmeasured_grandchild_attr.set_orig_status(Status::Done);
    let unmeasured_grandchild = unmeasured_child.create_as_last_child(unmeasured_grandchild_attr);

    let occurrence_id = occurrence.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());

    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: occurrence_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    // 120 (今回の見積) + 100 (計測済みactual) + 300 + 40 (計測漏れの見積) = 560。
    // 既存見積600から100%未満への補正は差分の1/4なので、次回見積は590になる。
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 590);
    let next_occurrence = parent
        .get_children()
        .unwrap()
        .into_iter()
        .find(|task| task.get_status().unwrap() != Status::Done)
        .expect("next repetition occurrence");
    assert_eq!(next_occurrence.get_estimated_work_seconds().unwrap(), 590);
    assert_eq!(occurrence.get_actual_work_seconds().unwrap(), 0);
    assert_eq!(measured_child.get_actual_work_seconds().unwrap(), 100);
    assert_eq!(unmeasured_child.get_actual_work_seconds().unwrap(), 0);
    assert_eq!(unmeasured_grandchild.get_actual_work_seconds().unwrap(), 0);
    assert_eq!(
        parent.duration_statistics().unwrap().values(),
        (1, 560.0, 0.0)
    );

    for (task, additional_actual_work_seconds, expected) in [
        (&next_occurrence, 680, (2, 620.0, 7200.0)),
        (&next_occurrence, 1, (2, 620.0, 7200.0)),
    ] {
        complete_task_with_fresh_factory(
            &mut repository,
            CompleteTaskInput {
                task_id: task.get_id().unwrap(),
                finished_at: fixed_now(),
                additional_actual_work_seconds,
                expected_actual_work_seconds: None,
            },
        )
        .unwrap();
        assert_eq!(parent.duration_statistics().unwrap().values(), expected);
    }

    let mut zero_attr = crate::test_support::new_task_attr("zero duration");
    zero_attr.set_estimated_work_seconds(0);
    let zero_occurrence = parent.create_as_last_child(zero_attr);
    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: zero_occurrence.get_id().unwrap(),
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();
    assert_eq!(
        parent.duration_statistics().unwrap().values(),
        (2, 620.0, 7200.0)
    );
}

#[test]
fn complete_task_繰り返しtaskは完了時の追加実績を自身の見積より優先する() {
    let parent = crate::test_support::new_task_handle("月次報告書").unwrap();
    parent.set_repetition_interval_days_opt(Some(30)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();

    let mut occurrence_attr = crate::test_support::new_task_attr("今回");
    occurrence_attr.set_estimated_work_seconds(999);
    let occurrence = parent.create_as_last_child(occurrence_attr);

    let mut child_attr = crate::test_support::new_task_attr("計測済みの子");
    child_attr.set_actual_work_seconds(100);
    child_attr.set_orig_status(Status::Done);
    let _child = occurrence.create_as_last_child(child_attr);

    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: occurrence.get_id().unwrap(),
            finished_at: fixed_now(),
            additional_actual_work_seconds: 300,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    // 300 (完了時に追加した今回のactual) + 100 (子のactual) = 400。
    // 既存見積600から100%未満への補正は差分の1/4なので、次回見積は550になる。
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 550);
    assert_eq!(occurrence.get_actual_work_seconds().unwrap(), 300);
}

#[test]
fn complete_task_subtreeのみなし実績overflowでは状態を変更しない() {
    let parent = crate::test_support::new_task_handle("月次報告書").unwrap();
    parent.set_repetition_interval_days_opt(Some(30)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();

    let mut occurrence_attr = crate::test_support::new_task_attr("今回");
    occurrence_attr.set_estimated_work_seconds(1);
    let occurrence = parent.create_as_last_child(occurrence_attr);
    let occurrence_id = occurrence.get_id().unwrap();

    let mut child_attr = crate::test_support::new_task_attr("巨大な実績");
    child_attr.set_actual_work_seconds(i64::MAX);
    child_attr.set_orig_status(Status::Done);
    let _child = occurrence.create_as_last_child(child_attr);

    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let children_before = parent.get_children().unwrap().len();

    let actual = complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: occurrence_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    );

    assert_eq!(
        actual,
        Err(ApplicationError::InvalidInput {
            field: "actual_work_seconds",
            reason: "subtree accounted work overflow",
        })
    );
    assert_eq!(occurrence.get_status().unwrap(), Status::Todo);
    assert_eq!(occurrence.get_end_time_opt().unwrap(), None);
    assert_eq!(occurrence.get_actual_work_seconds().unwrap(), 0);
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 600);
    assert_eq!(parent.get_children().unwrap().len(), children_before);
}

#[test]
fn complete_task_反復child追加のhierarchy_grant失敗で全状態を変更しない() {
    let parent = crate::test_support::new_task_handle("ルーチン").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();
    let statistics = DurationStatistics::new(2, 600.0, 7200.0).unwrap();
    parent.set_duration_statistics(statistics).unwrap();
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("今回"));
    child
        .set_pending_until(fixed_now() + Duration::days(2))
        .unwrap();
    let parent_pending_before = parent.get_pending_until().unwrap();
    let parent_status_before = parent.get_orig_status().unwrap();
    child.set_actual_work_seconds(100).unwrap();
    let child_id = child.get_id().unwrap();
    let child_status_before = child.get_status().unwrap();
    let child_actual_before = child.get_actual_work_seconds().unwrap();
    let child_end_before = child.get_end_time_opt().unwrap();
    let parent_estimate_before = parent.get_estimated_work_seconds().unwrap();
    let child_ids_before = parent
        .get_children()
        .unwrap()
        .into_iter()
        .map(|task| task.get_id().unwrap())
        .collect::<Vec<_>>();
    let revision_before = parent.get_persistent_mutation_revision().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());
    let mut next_id = || Uuid::from_u128(0x2903);
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);

    let actual = parent.with_hierarchy_edit_prohibition_for_test(|| {
        complete_task(
            &mut repository,
            CompleteTaskInput {
                task_id: child_id,
                finished_at: fixed_now(),
                additional_actual_work_seconds: 50,
                expected_actual_work_seconds: None,
            },
            &mut factory,
            &mut TestFreeTimeManager::new(24 * 60),
            DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        )
    });

    assert_eq!(
        actual,
        Err(ApplicationError::TaskTree(TaskTreeError::HierarchyGrant))
    );
    assert_eq!(child.get_status().unwrap(), child_status_before);
    assert_eq!(
        child.get_actual_work_seconds().unwrap(),
        child_actual_before
    );
    assert_eq!(child.get_end_time_opt().unwrap(), child_end_before);
    assert_eq!(
        parent.get_estimated_work_seconds().unwrap(),
        parent_estimate_before
    );
    assert_eq!(
        parent
            .get_children()
            .unwrap()
            .into_iter()
            .map(|task| task.get_id().unwrap())
            .collect::<Vec<_>>(),
        child_ids_before
    );
    assert_eq!(
        parent.get_persistent_mutation_revision().unwrap(),
        revision_before
    );
    assert_eq!(parent.get_pending_until().unwrap(), parent_pending_before);
    assert_eq!(parent.get_orig_status().unwrap(), parent_status_before);
    assert_eq!(parent.duration_statistics().unwrap(), statistics);
}

#[test]
fn complete_task_反復taskのuuidが既存taskと衝突する場合は変更しない() {
    let parent = crate::test_support::new_task_handle("ルーチン").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("今回"));
    child.set_actual_work_seconds(100).unwrap();
    let child_id = child.get_id().unwrap();
    let duplicate_id = Uuid::from_u128(0x103);
    let existing_task = TaskHandle::with_identity("既存task", duplicate_id, fixed_now()).unwrap();
    let mut repository = TestTaskRepository::new(vec![parent.clone(), existing_task], fixed_now());
    let children_before = parent
        .get_children()
        .unwrap()
        .into_iter()
        .map(|task| task.get_id().unwrap())
        .collect::<Vec<_>>();
    let mut next_id = || duplicate_id;
    let mut factory = TaskFactory::new(fixed_now(), &mut next_id);

    let actual = complete_task(
        &mut repository,
        CompleteTaskInput {
            task_id: child_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 50,
            expected_actual_work_seconds: None,
        },
        &mut factory,
        &mut TestFreeTimeManager::new(24 * 60),
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    );

    assert!(matches!(
        actual,
        Err(ApplicationError::ProjectRegistration(
            ProjectRegistrationError::DuplicateTaskId(id)
        )) if id == duplicate_id
    ));
    assert_eq!(child.get_status().unwrap(), Status::Todo);
    assert_eq!(child.get_end_time_opt().unwrap(), None);
    assert_eq!(child.get_actual_work_seconds().unwrap(), 100);
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 600);
    assert_eq!(
        parent
            .get_children()
            .unwrap()
            .into_iter()
            .map(|task| task.get_id().unwrap())
            .collect::<Vec<_>>(),
        children_before
    );
}

#[test]
fn complete_task_反復taskはoperation固定のidentityを使う() {
    let parent = crate::test_support::new_task_handle("ルーチン").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("今回"));
    let child_id = child.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![parent], fixed_now());
    let operation_now = Local.with_ymd_and_hms(2026, 8, 12, 14, 15, 16).unwrap();
    let expected_id = Uuid::from_u128(0x102);
    let id_call_count = Cell::new(0);
    let mut next_id = || {
        id_call_count.set(id_call_count.get() + 1);
        expected_id
    };
    let mut factory = TaskFactory::new(operation_now, &mut next_id);

    let output = complete_task(
        &mut repository,
        CompleteTaskInput {
            task_id: child_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
        &mut factory,
        &mut TestFreeTimeManager::new(24 * 60),
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();

    assert_eq!(output.next_repetition_task_id, Some(expected_id));
    assert_eq!(id_call_count.get(), 1);
    let next_task = repository.get_by_id(expected_id).unwrap().unwrap();
    assert_eq!(next_task.get_id().unwrap(), expected_id);
    assert_eq!(next_task.get_create_time().unwrap(), operation_now);
}

#[test]
fn complete_task_repetition_anchor_deadlineは元の期限サイクルを維持する() {
    let next_child = next_child_after_finish(
        RepetitionAnchor::Deadline,
        0,
        Local.with_ymd_and_hms(2026, 5, 16, 9, 30, 15).unwrap(),
        Some(Local.with_ymd_and_hms(2026, 5, 16, 23, 59, 59).unwrap()),
        Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap(),
    );

    assert_eq!(
        next_child.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 5, 23, 23, 59, 59).unwrap())
    );
}

#[test]
fn complete_task_repetition_anchor_completionは完了日から次回期限を決める() {
    let next_child = next_child_after_finish(
        RepetitionAnchor::Completion,
        0,
        Local.with_ymd_and_hms(2026, 5, 16, 9, 30, 15).unwrap(),
        Some(Local.with_ymd_and_hms(2026, 5, 16, 23, 59, 59).unwrap()),
        Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap(),
    );

    assert_eq!(
        next_child.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 5, 24, 23, 59, 59).unwrap())
    );
}

#[test]
fn complete_task_days_in_advanceはstart_timeだけ前倒しする() {
    let next_child = next_child_after_finish(
        RepetitionAnchor::Deadline,
        2,
        Local.with_ymd_and_hms(2026, 5, 16, 9, 30, 15).unwrap(),
        Some(Local.with_ymd_and_hms(2026, 5, 16, 23, 59, 59).unwrap()),
        Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap(),
    );

    assert_eq!(
        next_child.get_start_time().unwrap(),
        Local.with_ymd_and_hms(2026, 5, 21, 9, 30, 15).unwrap()
    );
    assert_eq!(
        next_child.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 5, 23, 23, 59, 59).unwrap())
    );
}

#[test]
fn complete_task_deadlineがない場合はcompletionにfallbackする() {
    let next_child = next_child_after_finish(
        RepetitionAnchor::Deadline,
        0,
        Local.with_ymd_and_hms(2026, 5, 16, 9, 30, 15).unwrap(),
        None,
        Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap(),
    );

    assert_eq!(
        next_child.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 5, 24, 23, 59, 59).unwrap())
    );
}

#[test]
fn complete_task_繰り返し親のatomicを次回子タスクに引き継ぐ() {
    let parent_task = crate::test_support::new_task_handle("atomic source contract").unwrap();
    parent_task
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    parent_task.set_atomic(true).unwrap();
    parent_task
        .set_start_time(Local.with_ymd_and_hms(2026, 5, 10, 9, 0, 0).unwrap())
        .unwrap();
    parent_task
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap()))
        .unwrap();
    parent_task
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(10, 0, 0).unwrap()))
        .unwrap();

    let mut child_task_attr =
        TaskAttr::with_identity("atomic occurrence contract", Uuid::new_v4(), fixed_now());
    child_task_attr.set_start_time(Local.with_ymd_and_hms(2026, 5, 16, 9, 0, 0).unwrap());
    child_task_attr
        .set_deadline_time_opt(Some(Local.with_ymd_and_hms(2026, 5, 16, 10, 0, 0).unwrap()))
        .unwrap();
    let child_task = parent_task.create_as_last_child(child_task_attr);

    let finished_at = Local.with_ymd_and_hms(2026, 5, 16, 10, 0, 0).unwrap();
    let mut repository = TestTaskRepository::new(vec![parent_task.clone()], finished_at);
    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child_task.get_id().unwrap(),
            finished_at,
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    let next_child = parent_task
        .get_children()
        .unwrap()
        .into_iter()
        .find(|task| task.get_status().unwrap() != Status::Done)
        .expect("next repetition child");
    assert!(next_child.get_atomic().unwrap());
}

#[test]
fn complete_task_繰り返し親のfixed_startを次回子タスクに引き継ぐ() {
    let parent_task = crate::test_support::new_task_handle("通勤").unwrap();
    parent_task
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    parent_task.set_fixed_start(true).unwrap();
    let child_task =
        parent_task.create_as_last_child(crate::test_support::new_task_attr("今回の通勤"));
    assert!(!child_task.get_fixed_start().unwrap());

    let mut repository = TestTaskRepository::new(vec![parent_task.clone()], fixed_now());
    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child_task.get_id().unwrap(),
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    assert!(!child_task.get_fixed_start().unwrap());
    let next_child = parent_task
        .get_children()
        .unwrap()
        .into_iter()
        .find(|task| task.get_status().unwrap() != Status::Done)
        .expect("next repetition child");
    assert!(next_child.get_fixed_start().unwrap());
}

#[test]
fn complete_task_約した繰り返し子のfixed_atomicを親から次回子へ引き継ぐ() {
    let parent_task = crate::test_support::new_task_handle("通勤").unwrap();
    parent_task
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let child_task =
        parent_task.create_as_last_child(crate::test_support::new_task_attr("今回の通勤"));
    let appointment_start = Local.with_ymd_and_hms(2026, 8, 11, 13, 0, 0).unwrap();
    child_task.make_appointment(appointment_start).unwrap();
    assert!(parent_task.get_fixed_start().unwrap());
    assert!(parent_task.get_atomic().unwrap());

    let finished_at = Local.with_ymd_and_hms(2026, 8, 11, 13, 15, 0).unwrap();
    let mut repository = TestTaskRepository::new(vec![parent_task.clone()], finished_at);
    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child_task.get_id().unwrap(),
            finished_at,
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    let next_child = parent_task
        .get_children()
        .unwrap()
        .into_iter()
        .find(|task| task.get_status().unwrap() != Status::Done)
        .expect("next repetition child");
    assert!(next_child.get_fixed_start().unwrap());
    assert!(next_child.get_atomic().unwrap());
}

#[test]
fn complete_task_繰り返し親がflexibleならfixed_startの子からもflexibleな次回子を生成する() {
    let parent_task = crate::test_support::new_task_handle("通勤").unwrap();
    parent_task
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let child_task =
        parent_task.create_as_last_child(crate::test_support::new_task_attr("今回の通勤"));
    child_task.set_fixed_start(true).unwrap();

    let mut repository = TestTaskRepository::new(vec![parent_task.clone()], fixed_now());
    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child_task.get_id().unwrap(),
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    assert!(child_task.get_fixed_start().unwrap());
    let next_child = parent_task
        .get_children()
        .unwrap()
        .into_iter()
        .find(|task| task.get_status().unwrap() != Status::Done)
        .expect("next repetition child");
    assert!(!next_child.get_fixed_start().unwrap());
}

#[test]
fn complete_task_負の追加実績を拒否して変更しない() {
    let task = crate::test_support::new_task_handle("完了対象").unwrap();
    task.set_actual_work_seconds(120).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());

    let actual = complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: -1,
            expected_actual_work_seconds: None,
        },
    );

    assert!(matches!(
        actual,
        Err(ApplicationError::InvalidInput {
            field: "additional_actual_work_seconds",
            ..
        })
    ));
    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_status().unwrap(), Status::Todo);
    assert_eq!(task.get_actual_work_seconds().unwrap(), 120);
    assert_eq!(task.get_end_time_opt().unwrap(), None);
}

#[test]
fn complete_task_実績加算がoverflowする場合はerrorにして変更しない() {
    let task = crate::test_support::new_task_handle("完了対象").unwrap();
    task.set_actual_work_seconds(i64::MAX).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());

    let actual = catch_unwind(AssertUnwindSafe(|| {
        complete_task_with_fresh_factory(
            &mut repository,
            CompleteTaskInput {
                task_id,
                finished_at: fixed_now(),
                additional_actual_work_seconds: 1,
                expected_actual_work_seconds: None,
            },
        )
    }));

    assert!(matches!(
        actual,
        Ok(Err(ApplicationError::InvalidInput {
            field: "additional_actual_work_seconds",
            ..
        }))
    ));
    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_status().unwrap(), Status::Todo);
    assert_eq!(task.get_actual_work_seconds().unwrap(), i64::MAX);
    assert_eq!(task.get_end_time_opt().unwrap(), None);
}

#[test]
fn update_use_cases_見積もり実績締切カテゴリを設定して解除する() {
    let task = crate::test_support::new_task_handle("更新").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());
    let deadline = Local.with_ymd_and_hms(2026, 8, 20, 23, 59, 59).unwrap();

    set_estimate(&mut repository, task_id, 45 * 60).unwrap();
    set_actual_work(&mut repository, task_id, 900).unwrap();
    set_deadline(&mut repository, task_id, Some(deadline)).unwrap();
    set_category(&mut repository, task_id, Some(ProjectCategory::Recovery)).unwrap();

    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_estimated_work_seconds().unwrap(), 45 * 60);
    assert_eq!(task.get_actual_work_seconds().unwrap(), 900);
    assert_eq!(task.get_deadline_time_opt().unwrap(), Some(deadline));
    assert_eq!(
        task.get_project_category_opt().unwrap(),
        Some(ProjectCategory::Recovery)
    );

    set_deadline(&mut repository, task_id, None).unwrap();
    set_category(&mut repository, task_id, None).unwrap();
    assert_eq!(task.get_deadline_time_opt().unwrap(), None);
    assert_eq!(task.get_project_category_opt().unwrap(), None);
}

#[test]
fn update_use_cases_未知uuidはtask_not_foundを返す() {
    let mut repository = TestTaskRepository::new(vec![], fixed_now());
    let task_id = Uuid::new_v4();

    assert_eq!(
        set_estimate(&mut repository, task_id, 10 * 60),
        Err(ApplicationError::TaskNotFound(task_id))
    );
    assert_eq!(
        set_actual_work(&mut repository, task_id, 10),
        Err(ApplicationError::TaskNotFound(task_id))
    );
    assert_eq!(
        breakdown_task_with_fresh_factory(
            &mut repository,
            BreakdownTaskInput {
                parent_id: task_id,
                names: vec!["子".to_string()],
                pending_until: None,
            }
        ),
        Err(ApplicationError::TaskNotFound(task_id))
    );
    assert_eq!(
        defer_task(&mut repository, task_id, fixed_now()),
        Err(ApplicationError::TaskNotFound(task_id))
    );
    assert_eq!(
        complete_task_with_fresh_factory(
            &mut repository,
            CompleteTaskInput {
                task_id,
                finished_at: fixed_now(),
                additional_actual_work_seconds: 0,
                expected_actual_work_seconds: None,
            }
        ),
        Err(ApplicationError::TaskNotFound(task_id))
    );
    assert_eq!(
        set_deadline(&mut repository, task_id, None),
        Err(ApplicationError::TaskNotFound(task_id))
    );
    assert_eq!(
        set_category(&mut repository, task_id, None),
        Err(ApplicationError::TaskNotFound(task_id))
    );
}

#[test]
fn set_actual_work_負数を拒否して変更しない() {
    let task = crate::test_support::new_task_handle("実績更新対象").unwrap();
    task.set_actual_work_seconds(900).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());

    assert_eq!(
        set_actual_work(&mut repository, task_id, -1),
        Err(ApplicationError::InvalidInput {
            field: "actual_work_seconds",
            reason: "must not be negative",
        })
    );
    assert_eq!(
        repository
            .get_by_id(task_id)
            .unwrap()
            .unwrap()
            .get_actual_work_seconds()
            .unwrap(),
        900
    );
}

#[test]
fn set_estimate_負数を拒否して変更しない() {
    let task = crate::test_support::new_task_handle("更新対象").unwrap();
    task.set_estimated_work_seconds(30 * 60).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());

    let negative = set_estimate(&mut repository, task_id, -1);
    assert!(matches!(
        negative,
        Err(ApplicationError::InvalidInput {
            field: "estimated_work_seconds",
            ..
        })
    ));
    assert_eq!(
        repository
            .get_by_id(task_id)
            .unwrap()
            .unwrap()
            .get_estimated_work_seconds()
            .unwrap(),
        30 * 60
    );
}

#[test]
fn set_estimate_duration範囲外は属性とrevisionを変更しない() {
    let task = crate::test_support::new_task_handle("更新対象").unwrap();
    let task_id = task.get_id().unwrap();
    task.set_deadline_time_opt(Some(fixed_now())).unwrap();
    let revision = task.get_persistent_mutation_revision().unwrap();
    let original_estimate = task.get_estimated_work_seconds().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());

    let actual = set_estimate(&mut repository, task_id, i64::MAX);

    assert!(matches!(
        actual,
        Err(ApplicationError::TaskTree(
            TaskTreeError::DeadlineCalculation {
                task_id: error_task_id,
                field: "estimated_work_seconds",
                source: crate::entity::datetime::DeadlineCalculationError::DurationOutOfRange {
                    operation: "deadline_pending_limit",
                    ..
                },
            }
        )) if error_task_id == task_id
    ));
    let observed = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(
        observed.get_estimated_work_seconds().unwrap(),
        original_estimate
    );
    assert_eq!(
        observed.get_persistent_mutation_revision().unwrap(),
        revision
    );
}

#[test]
fn set_estimate_日時減算範囲外は属性とrevisionを変更しない() {
    let task = crate::test_support::new_task_handle("更新対象").unwrap();
    let task_id = task.get_id().unwrap();
    task.set_deadline_time_opt(Some(fixed_now())).unwrap();
    let revision = task.get_persistent_mutation_revision().unwrap();
    let original_estimate = task.get_estimated_work_seconds().unwrap();
    let mut repository = TestTaskRepository::new(vec![task], fixed_now());
    let estimated_work_seconds = 10_000_000_000_000_i64;

    let actual = set_estimate(&mut repository, task_id, estimated_work_seconds);

    assert!(matches!(
        actual,
        Err(ApplicationError::TaskTree(
            TaskTreeError::DeadlineCalculation {
                task_id: error_task_id,
                field: "estimated_work_seconds",
                source: crate::entity::datetime::DeadlineCalculationError::DateTimeOutOfRange {
                    operation: "deadline_pending_limit",
                    ..
                },
            }
        )) if error_task_id == task_id
    ));
    let observed = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(
        observed.get_estimated_work_seconds().unwrap(),
        original_estimate
    );
    assert_eq!(
        observed.get_persistent_mutation_revision().unwrap(),
        revision
    );
}

#[test]
fn write_use_cases_repositoryをsaveしない() {
    let root = crate::test_support::new_task_handle("親").unwrap();
    let root_id = root.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![root], fixed_now());

    let created_id = create_task_with_fresh_factory(
        &mut repository,
        CreateTaskInput {
            name: "新規".to_string(),
            estimated_work_seconds: None,
            pending_until: None,
        },
    )
    .unwrap();
    let child_id = breakdown_task_with_fresh_factory(
        &mut repository,
        BreakdownTaskInput {
            parent_id: root_id,
            names: vec!["子".to_string()],
            pending_until: None,
        },
    )
    .unwrap()[0];
    defer_task(&mut repository, child_id, fixed_now()).unwrap();
    set_estimate(&mut repository, child_id, 10 * 60).unwrap();
    set_deadline(&mut repository, child_id, Some(fixed_now())).unwrap();
    set_category(&mut repository, child_id, Some(ProjectCategory::Investment)).unwrap();
    complete_task_with_fresh_factory(
        &mut repository,
        CompleteTaskInput {
            task_id: child_id,
            finished_at: fixed_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
    )
    .unwrap();

    assert!(repository.get_by_id(created_id).unwrap().is_some());
    assert_eq!(repository.save_count(), 0);
}

#[test]
fn recurring_estimate_probability_handles_missing_history_and_exact_boundaries() {
    let now = fixed_now();
    let source = TaskHandle::with_identity("routine", Uuid::new_v4(), now).unwrap();
    source.set_repetition_interval_days_opt(Some(1)).unwrap();
    let occurrence = source
        .create_child(TaskAttr::with_identity("occurrence", Uuid::new_v4(), now))
        .unwrap();
    occurrence.set_estimated_work_seconds(1_200).unwrap();
    let child = occurrence
        .create_child(TaskAttr::with_identity("step", Uuid::new_v4(), now))
        .unwrap();
    child.set_estimated_work_seconds(600).unwrap();

    source
        .set_duration_statistics(DurationStatistics::new(1, 1_800.0, 0.0).unwrap())
        .unwrap();
    assert_eq!(
        super::estimate_success_percentage(&occurrence).unwrap(),
        None
    );
    source
        .set_duration_statistics(DurationStatistics::new(2, 1_800.0, 0.0).unwrap())
        .unwrap();
    assert_eq!(super::estimate_success_percentage(&source).unwrap(), None);
    assert_eq!(super::estimate_success_percentage(&child).unwrap(), None);
    assert_eq!(
        super::estimate_success_percentage(&occurrence).unwrap(),
        Some(100)
    );

    child.set_actual_work_seconds(599).unwrap();
    assert_eq!(
        super::estimate_success_percentage(&occurrence).unwrap(),
        Some(0)
    );
    child.set_actual_work_seconds(600).unwrap();
    occurrence.set_actual_work_seconds(1_201).unwrap();
    assert_eq!(
        super::estimate_success_percentage(&occurrence).unwrap(),
        Some(0)
    );
}

#[test]
fn complete_task_resumes_repetition_duration_updates_when_reenabled() {
    let parent = crate::test_support::new_task_handle("routine").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent.set_estimated_work_seconds(600).unwrap();
    parent
        .set_repetition_duration_updates_enabled(false)
        .unwrap();
    let statistics = DurationStatistics::new(1, 600.0, 0.0).unwrap();
    parent.set_duration_statistics(statistics).unwrap();

    let occurrence = parent.create_as_last_child(crate::test_support::new_task_attr("occurrence"));
    let mut child_attr = crate::test_support::new_task_attr("completed child");
    child_attr.set_actual_work_seconds(i64::MAX);
    child_attr.set_orig_status(Status::Done);
    occurrence.create_as_last_child(child_attr);
    let mut repository = TestTaskRepository::new(vec![parent.clone()], fixed_now());

    let complete = |repository: &mut TestTaskRepository, task_id| {
        complete_task_with_fresh_factory(
            repository,
            CompleteTaskInput {
                task_id,
                finished_at: fixed_now(),
                additional_actual_work_seconds: 1000,
                expected_actual_work_seconds: None,
            },
        )
        .unwrap()
        .next_repetition_task_id
        .unwrap()
    };
    let next_id = complete(&mut repository, occurrence.get_id().unwrap());
    let next = repository.get_by_id(next_id).unwrap().unwrap();
    assert_eq!(occurrence.get_status().unwrap(), Status::Done);
    assert_eq!(occurrence.get_actual_work_seconds().unwrap(), 1000);
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 600);
    assert_eq!(next.get_estimated_work_seconds().unwrap(), 600);
    assert_eq!(parent.duration_statistics().unwrap(), statistics);

    parent
        .set_repetition_duration_updates_enabled(true)
        .unwrap();
    let following_id = complete(&mut repository, next_id);
    let following = repository.get_by_id(following_id).unwrap().unwrap();
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 900);
    assert_eq!(following.get_estimated_work_seconds().unwrap(), 900);
    assert_eq!(
        parent.duration_statistics().unwrap().values(),
        (2, 800.0, 80000.0)
    );
}
