use super::*;
use crate::adapter::gateway::free_time_manager::FreeTimeManager;
use crate::adapter::gateway::task_repository::TaskRepository;
use crate::application::interface::TaskRepositoryTrait;
use crate::application::schedule_use_case::get_schedule;
use crate::entity::datetime::{LogicalDateTimePolicy, DEFAULT_START_OF_DAY_TIME};
use chrono::TimeZone;
use std::{fs, path::PathBuf};

struct Storage(PathBuf);

impl Storage {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("schronu-day-start-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn load(&self, now: DateTime<Local>, policy: LogicalDateTimePolicy) -> TaskRepository {
        let mut repo = TaskRepository::new(self.0.to_str().unwrap());
        repo.set_logical_date_time_policy(policy);
        repo.sync_clock(now).unwrap();
        repo.load().unwrap();
        repo
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn at(day: u32, hour: u32, minute: u32, second: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2030, 1, day, hour, minute, second)
        .single()
        .unwrap()
}

fn policy(hour: u32, minute: u32, end: i64) -> LogicalDateTimePolicy {
    LogicalDateTimePolicy::with_start_of_day_time(
        NaiveTime::from_hms_opt(hour, minute, 0).unwrap(),
        end,
    )
}

#[test]
fn 新規繰返は現在の開始基準と省略締切を保存し明示時刻を維持する() {
    let storage = Storage::new();
    let now = at(10, 12, 0, 0);
    let repo = storage.load(now, policy(1, 30, -360));
    let root = TaskHandle::with_identity("creation contract", Uuid::new_v4(), now).unwrap();
    let mut repo = repo;
    let root_id = root.get_id().unwrap();
    repo.start_new_project(root.clone()).unwrap();
    for (start_time, deadline_time) in [
        (None, None),
        (
            Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
            Some(NaiveTime::from_hms_opt(17, 0, 0).unwrap()),
        ),
    ] {
        let mut next_id = Uuid::new_v4;
        create_repetition(
            &repo,
            CreateRepetitionInput {
                parent_id: root_id,
                name: "template contract".into(),
                estimated_work_seconds: 60,
                interval_days: 7,
                start_time,
                deadline_time,
            },
            &mut TaskFactory::new(now, &mut next_id),
        )
        .unwrap();
        let source = root.get_children().unwrap().pop().unwrap();
        assert_eq!(
            source.get_repetition_day_start_time_opt().unwrap(),
            Some(NaiveTime::from_hms_opt(1, 30, 0).unwrap())
        );
        assert_eq!(
            source.get_repetition_start_time_opt().unwrap(),
            Some(start_time.unwrap_or(NaiveTime::from_hms_opt(1, 30, 0).unwrap()))
        );
        assert_eq!(
            source.get_repetition_deadline_time_opt().unwrap(),
            Some(deadline_time.unwrap_or(NaiveTime::from_hms_opt(1, 29, 59).unwrap()))
        );
        let child = source.get_children().unwrap().pop().unwrap();
        assert!(child.get_start_time().unwrap() < child.get_deadline_time_opt().unwrap().unwrap());
    }
    repo.save().unwrap();
    let restored = storage.load(now, policy(6, 0, 30));
    for source in restored
        .get_by_id(root_id)
        .unwrap()
        .unwrap()
        .get_children()
        .unwrap()
    {
        assert_eq!(
            source.get_repetition_day_start_time_opt().unwrap(),
            Some(NaiveTime::from_hms_opt(1, 30, 0).unwrap())
        );
    }
}

fn complete_occurrence(repo: &mut TaskRepository, id: Uuid, now: DateTime<Local>) -> Uuid {
    let mut free = FreeTimeManager::new();
    free.set_logical_date_time_policy(repo.logical_date_time_policy());
    let offset = repo.logical_date_time_policy().end_of_day_offset_minutes();
    let mut next_id = Uuid::new_v4;
    complete_task(
        repo,
        CompleteTaskInput {
            task_id: id,
            finished_at: now,
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
        &mut TaskFactory::new(now, &mut next_id),
        &mut free,
        offset,
    )
    .unwrap()
    .next_repetition_task_id
    .unwrap()
}

#[test]
fn 開始設定を往復しても旧新繰返の発生窓と保存時刻を維持する() {
    let storage = Storage::new();
    let now = at(10, 12, 0, 0);
    let mut repo = storage.load(now, policy(6, 0, 30));
    let mut ids = Vec::new();
    for hour in [6, 1] {
        let source =
            TaskHandle::with_identity("recurrence window contract", Uuid::new_v4(), now).unwrap();
        source.set_repetition_interval_days_opt(Some(7)).unwrap();
        source
            .set_repetition_day_start_time_opt(Some(NaiveTime::from_hms_opt(hour, 0, 0).unwrap()))
            .unwrap();
        source
            .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(hour, 0, 0).unwrap()))
            .unwrap();
        source
            .set_repetition_deadline_time_opt(Some(
                NaiveTime::from_hms_opt(hour - 1, 59, 59).unwrap(),
            ))
            .unwrap();
        let mut attr =
            TaskAttr::with_identity("persisted occurrence contract", Uuid::new_v4(), now);
        attr.set_start_time(at(10, hour, 0, 0));
        attr.set_estimated_work_seconds(60);
        attr.set_deadline_time_opt(Some(at(11, hour - 1, 59, 59)))
            .unwrap();
        let child = source.create_child(attr).unwrap();
        ids.push((source.get_id().unwrap(), child.get_id().unwrap(), hour));
        repo.start_new_project(source).unwrap();
    }
    repo.save().unwrap();
    for (now, current_policy, expected_day) in [
        (at(11, 12, 0, 0), policy(1, 0, -360), 17),
        (at(18, 12, 0, 0), policy(6, 0, 30), 24),
    ] {
        repo = storage.load(now, current_policy);
        let schedule = get_schedule(&repo).unwrap();
        assert!(schedule
            .iter()
            .all(|row| row.scheduled_end >= row.scheduled_start));
        for (source_id, id, hour) in &mut ids {
            let next = complete_occurrence(&mut repo, *id, now);
            let task = repo.get_by_id(next).unwrap().unwrap();
            assert_eq!(
                task.get_start_time().unwrap(),
                at(expected_day, *hour, 0, 0)
            );
            assert_eq!(
                task.get_deadline_time_opt().unwrap(),
                Some(at(expected_day + 1, *hour - 1, 59, 59))
            );
            assert!(
                task.get_start_time().unwrap() < task.get_deadline_time_opt().unwrap().unwrap()
            );
            assert_eq!(
                repo.get_by_id(*source_id)
                    .unwrap()
                    .unwrap()
                    .get_repetition_day_start_time_opt()
                    .unwrap(),
                Some(NaiveTime::from_hms_opt(*hour, 0, 0).unwrap())
            );
            *id = next;
        }
        repo.save().unwrap();
    }
    let restored = storage.load(at(18, 12, 0, 0), policy(6, 0, 30));
    for (_, id, hour) in ids {
        assert_eq!(
            restored
                .get_by_id(id)
                .unwrap()
                .unwrap()
                .get_start_time()
                .unwrap(),
            at(24, hour, 0, 0)
        );
    }
}

#[test]
fn 保存発生基準と前倒しは締切前の開始を維持する() {
    let boundary = policy(6, 0, 30);
    for advance in [0, 3] {
        let occurrence = next_repetition_occurrence_times_with_policy(
            boundary,
            at(11, 5, 59, 59),
            7,
            DEFAULT_START_OF_DAY_TIME,
            NaiveTime::from_hms_opt(5, 59, 59).unwrap(),
            advance,
        )
        .unwrap();
        assert_eq!(occurrence.start_time, at(17 - advance as u32, 6, 0, 0));
        assert_eq!(occurrence.deadline_time, at(18, 5, 59, 59));
    }
}

fn source_with_occurrence(
    repo: &mut TaskRepository,
    basis_hour: u32,
    anchor: RepetitionAnchor,
    advance: i64,
) -> (TaskHandle, Uuid) {
    let now = repo.get_last_synced_time();
    let source =
        TaskHandle::with_identity("mixed basis source contract", Uuid::new_v4(), now).unwrap();
    source.set_repetition_interval_days_opt(Some(7)).unwrap();
    source
        .set_repetition_day_start_time_opt(Some(NaiveTime::from_hms_opt(basis_hour, 0, 0).unwrap()))
        .unwrap();
    source
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(basis_hour, 0, 0).unwrap()))
        .unwrap();
    source
        .set_repetition_deadline_time_opt(Some(
            NaiveTime::from_hms_opt(basis_hour - 1, 59, 59).unwrap(),
        ))
        .unwrap();
    source.set_repetition_anchor(anchor).unwrap();
    source.set_days_in_advance(advance).unwrap();
    source.set_estimated_work_seconds(60).unwrap();
    let mut attr = TaskAttr::with_identity("mixed basis occurrence contract", Uuid::new_v4(), now);
    attr.set_start_time(at(10, basis_hour, 0, 0));
    attr.set_estimated_work_seconds(60);
    attr.set_deadline_time_opt(Some(at(11, basis_hour - 1, 59, 59)))
        .unwrap();
    let child = source.create_child(attr).unwrap();
    let id = child.get_id().unwrap();
    repo.start_new_project(source.clone()).unwrap();
    (source, id)
}

#[test]
fn 完了起点とskip_nextと前倒しは保存した開始基準で次回を生成する() {
    for skipped in [false, true] {
        let storage = Storage::new();
        let now = at(12, 3, 0, 0);
        let mut repo = storage.load(now, policy(1, 0, -360));
        let (source, id) = source_with_occurrence(&mut repo, 6, RepetitionAnchor::Completion, 3);
        source.set_occurrence_skip(None, skipped).unwrap();
        repo.save().unwrap();
        repo = storage.load(now, policy(1, 0, -360));
        let next = complete_occurrence(&mut repo, id, now);
        let task = repo.get_by_id(next).unwrap().unwrap();
        let base_day = if skipped { 25 } else { 18 };
        assert_eq!(task.get_start_time().unwrap(), at(base_day - 3, 6, 0, 0));
        assert_eq!(
            task.get_deadline_time_opt().unwrap(),
            Some(at(base_day + 1, 5, 59, 59))
        );
        assert!(!repo
            .get_by_id(source.get_id().unwrap())
            .unwrap()
            .unwrap()
            .skip_next_occurrence()
            .unwrap());
    }
}

#[test]
fn 締切起点のskipと予測と完了生成は異なる現在基準でも同じ発生窓になる() {
    let storage = Storage::new();
    let now = at(11, 12, 0, 0);
    let mut repo = storage.load(now, policy(1, 0, -360));
    let (source, id) = source_with_occurrence(&mut repo, 6, RepetitionAnchor::Deadline, 2);
    source
        .set_occurrence_skip(Some(at(18, 5, 59, 59)), true)
        .unwrap();
    repo.save().unwrap();
    repo = storage.load(now, policy(1, 0, -360));
    let prediction=get_schedule(&repo).unwrap().into_iter().find(|row|matches!(row.occurrence,crate::application::schedule_use_case::ScheduleOccurrenceKey::Projected { source_task_id, deadline } if source_task_id==source.get_id().unwrap() && deadline==at(25,5,59,59))).expect("non-skipped recurrence is projected");
    assert_eq!(prediction.task.start_time, at(22, 6, 0, 0));
    let next = complete_occurrence(&mut repo, id, now);
    let task = repo.get_by_id(next).unwrap().unwrap();
    assert_eq!(task.get_start_time().unwrap(), prediction.task.start_time);
    assert_eq!(task.get_name().unwrap(), prediction.task.name);
    assert_eq!(
        task.get_deadline_time_opt().unwrap(),
        prediction.task.deadline_time
    );
}

#[test]
fn 次周期延期は現在基準に関係なくsourceの開始締切関係を保持する() {
    for (basis, current) in [(6, 1), (1, 6)] {
        let storage = Storage::new();
        let now = at(10, 12, 0, 0);
        let mut repo = storage.load(
            now,
            policy(current, 0, if current == 1 { -360 } else { 30 }),
        );
        let (_, id) = source_with_occurrence(&mut repo, basis, RepetitionAnchor::Deadline, 0);
        defer_routine_task(&mut repo, id).unwrap();
        repo.save().unwrap();
        repo = storage.load(
            now,
            policy(current, 0, if current == 1 { -360 } else { 30 }),
        );
        let task = repo.get_by_id(id).unwrap().unwrap();
        assert_eq!(task.get_start_time().unwrap(), at(17, basis, 0, 0));
        assert_eq!(
            task.get_deadline_time_opt().unwrap(),
            Some(at(18, basis - 1, 59, 59))
        );
    }
}

#[test]
fn 予測窓端は保存発生基準から生成した締切を現在基準へ分類して判定する() {
    use crate::application::schedule_use_case::ScheduleOccurrenceKey;
    for (basis, current, last_days) in [(6, 1, 7), (1, 6, 14)] {
        let storage = Storage::new();
        let now = at(11, 12, 0, 0);
        let current_policy = policy(current, 0, if current == 1 { -360 } else { 30 });
        let mut repo = storage.load(now, current_policy);
        let (source, _) = source_with_occurrence(&mut repo, basis, RepetitionAnchor::Deadline, 0);
        repo.save().unwrap();
        repo = storage.load(now, current_policy);
        let schedule = get_schedule(&repo).unwrap();
        let mut deadlines = schedule
            .iter()
            .filter_map(|row| match row.occurrence {
                ScheduleOccurrenceKey::Projected {
                    source_task_id,
                    deadline,
                } if source_task_id == source.get_id().unwrap() => Some(deadline),
                _ => None,
            })
            .collect::<Vec<_>>();
        deadlines.sort();
        deadlines.dedup();
        let expected_last = at(25, basis - 1, 59, 59) + Duration::days(last_days);
        assert_eq!(deadlines.last().copied(), Some(expected_last));
        let horizon_start = current_policy.try_logical_date(now).unwrap();
        let horizon_end = horizon_start + Duration::days(28);
        assert!(deadlines.iter().all(|deadline| {
            let date = current_policy.try_logical_date(*deadline).unwrap();
            date >= horizon_start && date < horizon_end
        }));
        assert!(!deadlines.contains(&(expected_last + Duration::days(7))));
    }
}

#[test]
fn 不整合な保存発生窓は開始より前の締切を生成せず理由付きerrorにする() {
    let error = next_repetition_occurrence_times_with_policy(
        policy(1, 0, -360),
        at(11, 5, 59, 59),
        7,
        NaiveTime::from_hms_opt(6, 0, 0).unwrap(),
        NaiveTime::from_hms_opt(5, 59, 59).unwrap(),
        0,
    )
    .err()
    .unwrap();
    assert!(matches!(
        error,
        ApplicationError::InvalidInput {
            field: "repetition_deadline_time",
            ..
        }
    ));
}

#[test]
fn 不整合な保存テンプレートの次周期延期は日時を変更しない() {
    for current in [1, 6] {
        let storage = Storage::new();
        let now = at(10, 12, 0, 0);
        let current_policy = policy(current, 0, if current == 1 { -360 } else { 30 });
        let mut repository = storage.load(now, current_policy);
        let (source, id) =
            source_with_occurrence(&mut repository, 1, RepetitionAnchor::Deadline, 0);
        source
            .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(6, 0, 0).unwrap()))
            .unwrap();
        source
            .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(5, 59, 59).unwrap()))
            .unwrap();
        repository.save().unwrap();
        repository = storage.load(now, current_policy);
        let before = repository
            .get_by_id(id)
            .unwrap()
            .unwrap()
            .snapshot()
            .unwrap();
        let mut free = FreeTimeManager::new();
        free.set_logical_date_time_policy(current_policy);

        for use_availability in [false, true] {
            let error = if use_availability {
                defer_routine_task_at_first_available(&mut repository, id, &mut free)
            } else {
                defer_routine_task(&mut repository, id)
            }
            .unwrap_err();
            assert!(matches!(
                error,
                ApplicationError::InvalidInput {
                    field: "repetition_deadline_time",
                    ..
                }
            ));
            assert_eq!(
                repository
                    .get_by_id(id)
                    .unwrap()
                    .unwrap()
                    .snapshot()
                    .unwrap(),
                before
            );
            assert!(!repository.has_pending_changes().unwrap());
        }
    }
}
