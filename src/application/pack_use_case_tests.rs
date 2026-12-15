use super::*;
use crate::entity::task::{Status, TaskHandle};
use crate::test_support::{TestFreeTimeManager, TestTaskRepository};
use chrono::{DateTime, Duration, FixedOffset, Local, NaiveDate, TimeZone};
use uuid::Uuid;

fn fixed_now() -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap()
}

fn anchor(now: DateTime<Local>) -> TaskHandle {
    let task = crate::test_support::new_task_handle("既存作業").unwrap();
    task.set_start_time(now).unwrap();
    task.set_estimated_work_seconds(60).unwrap();
    task.set_priority(-100).unwrap();
    task.sync_clock(now).unwrap();
    task
}

fn pending_task(
    name: &str,
    now: DateTime<Local>,
    pending_until: DateTime<Local>,
    work_minutes: i64,
    priority: i64,
) -> TaskHandle {
    let task = crate::test_support::new_task_handle(name).unwrap();
    task.sync_clock(now).unwrap();
    task.set_start_time(now).unwrap();
    task.set_estimated_work_seconds(work_minutes * 60).unwrap();
    task.set_priority(priority).unwrap();
    task.set_pending_until(pending_until).unwrap();
    task.set_orig_status(Status::Pending).unwrap();
    task
}

#[test]
fn pack_tasksはoperation時刻のlogical_date計算不能を伝搬しtaskを変更しない() {
    let local_datetime = NaiveDate::MIN.and_hms_opt(5, 59, 0).unwrap();
    let now = DateTime::<Local>::from_naive_utc_and_offset(
        local_datetime,
        FixedOffset::east_opt(0).unwrap(),
    );
    let task = crate::test_support::new_task_handle("対象").unwrap();
    let original_revision = task.get_persistent_mutation_revision().unwrap();
    let repository = TestTaskRepository::new(vec![task.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(60);

    let actual = pack_tasks_with_end_of_day_offset_minutes(
        &repository,
        &mut free_time_manager,
        END_OF_DAY_OFFSET_MINUTES,
    );

    assert_eq!(
        actual,
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "logical_date",
            datetime: now,
        })
    );
    assert_eq!(
        task.get_persistent_mutation_revision().unwrap(),
        original_revision
    );
}

#[test]
fn pack_tasks_同日同量なら優先度が高い順に前倒しする() {
    let now = fixed_now();
    let low = pending_task("低", now, now + Duration::days(10), 30, 1);
    let high = pending_task("高", now, now + Duration::days(10), 30, 9);
    let repository = TestTaskRepository::new(vec![anchor(now), low.clone(), high.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(120);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(
        actual
            .packed_tasks
            .iter()
            .map(|packed| packed.task_id)
            .collect::<Vec<_>>(),
        vec![high.get_id().unwrap(), low.get_id().unwrap()]
    );
    assert!(actual
        .packed_tasks
        .iter()
        .all(|packed| packed.target_date == NaiveDate::from_ymd_opt(2026, 8, 11).unwrap()));
    assert_eq!(high.get_start_time().unwrap(), now);
    assert!(high.get_pending_until().unwrap() < now + Duration::days(10));
}

#[test]
fn pack_tasks_同じ優先度では現在の予定日時が早い順に詰める() {
    let now = fixed_now();
    let later = pending_task("後", now, now + Duration::days(11), 30, 5);
    let earlier = pending_task("先", now, now + Duration::days(10), 30, 5);
    let repository =
        TestTaskRepository::new(vec![anchor(now), later.clone(), earlier.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(120);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(
        actual
            .packed_tasks
            .iter()
            .map(|packed| packed.task_id)
            .collect::<Vec<_>>(),
        vec![earlier.get_id().unwrap(), later.get_id().unwrap()]
    );
}

#[test]
fn pack_tasks_優先度と予定日時が同じならuuid昇順に詰める() {
    let now = fixed_now();
    let mut larger_id = pending_task("後", now, now + Duration::days(10), 30, 5);
    larger_id
        .set_id(Uuid::parse_str("00000000-0000-0000-0000-000000000002").unwrap())
        .unwrap();
    let mut smaller_id = pending_task("先", now, now + Duration::days(10), 30, 5);
    smaller_id
        .set_id(Uuid::parse_str("00000000-0000-0000-0000-000000000001").unwrap())
        .unwrap();
    let repository = TestTaskRepository::new(
        vec![anchor(now), larger_id.clone(), smaller_id.clone()],
        now,
    );
    let mut free_time_manager = TestFreeTimeManager::new(120);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(
        actual
            .packed_tasks
            .iter()
            .map(|packed| packed.task_id)
            .collect::<Vec<_>>(),
        vec![smaller_id.get_id().unwrap(), larger_id.get_id().unwrap()]
    );
}

#[test]
fn pack_tasks_配置ごとに余差を再計算して収まらないtaskをスキップする() {
    let now = fixed_now();
    let first = pending_task("1", now, now + Duration::days(1), 30, 3);
    let second = pending_task("2", now, now + Duration::days(1), 30, 2);
    let third = pending_task("3", now, now + Duration::days(1), 30, 1);
    let fourth = pending_task("4", now, now + Duration::days(1), 15, 0);
    let repository = TestTaskRepository::new(
        vec![
            anchor(now),
            first.clone(),
            second.clone(),
            third.clone(),
            fourth.clone(),
        ],
        now,
    );
    let mut free_time_manager = TestFreeTimeManager::new(120);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(
        actual
            .packed_tasks
            .iter()
            .map(|packed| packed.task_id)
            .collect::<Vec<_>>(),
        vec![
            first.get_id().unwrap(),
            second.get_id().unwrap(),
            fourth.get_id().unwrap()
        ]
    );
    assert_eq!(actual.skipped_tasks.len(), 1);
    assert_eq!(actual.skipped_tasks[0].task_id, third.get_id().unwrap());
    assert_eq!(third.get_pending_until().unwrap(), now + Duration::days(1));
}

#[test]
fn pack_tasksは固定予約の残作業を暦と同じく開始日に集計する() {
    let now = fixed_now();

    for actual_work_seconds in [45 * 60, 60 * 60] {
        let fixed = crate::test_support::new_task_handle("fixed-reservation").unwrap();
        fixed.sync_clock(now).unwrap();
        fixed.set_start_time(now).unwrap();
        fixed.set_estimated_work_seconds(60 * 60).unwrap();
        fixed.set_actual_work_seconds(actual_work_seconds).unwrap();
        fixed.set_fixed_start(true).unwrap();
        let candidate = pending_task("candidate", now, now + Duration::days(1), 30, 1);
        let repository = TestTaskRepository::new(vec![fixed, candidate.clone()], now);
        let mut free_time_manager = TestFreeTimeManager::new(60);

        let result = pack_tasks(&repository, &mut free_time_manager).unwrap();

        if actual_work_seconds == 3600 {
            assert_eq!(result.packed_tasks[0].task_id, candidate.get_id().unwrap());
        } else {
            assert!(result.packed_tasks.is_empty());
            assert_eq!(result.skipped_tasks[0].task_id, candidate.get_id().unwrap());
        }
    }
}

#[test]
fn pack_tasksは日跨ぎ固定予約だけでは空の翌日を補充しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 10, 12, 0, 0).unwrap();
    let fixed_start = Local.with_ymd_and_hms(2026, 8, 11, 5, 30, 0).unwrap();
    let fixed = crate::test_support::new_task_handle("fixed-crossing-boundary").unwrap();
    fixed.sync_clock(now).unwrap();
    fixed.set_start_time(fixed_start).unwrap();
    fixed.set_estimated_work_seconds(60 * 60).unwrap();
    fixed.set_fixed_start(true).unwrap();
    let candidate = pending_task("candidate", now, now + Duration::days(2), 30, 1);
    let original_pending_until = candidate.get_pending_until().unwrap();
    let repository = TestTaskRepository::new(vec![fixed, candidate.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(60);

    let result = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert!(result.packed_tasks.is_empty());
    assert_eq!(result.skipped_tasks[0].task_id, candidate.get_id().unwrap());
    assert_eq!(
        candidate.get_pending_until().unwrap(),
        original_pending_until
    );
}

#[test]
fn pack_tasksは日跨ぎ反復予約を暦と同じく開始日に集計する() {
    let now = Local.with_ymd_and_hms(2026, 8, 10, 12, 0, 0).unwrap();
    let fixed_start = Local.with_ymd_and_hms(2026, 8, 11, 5, 30, 0).unwrap();
    for (candidate_minutes, should_pack) in [(15, true), (30, false)] {
        let parent = crate::test_support::new_task_handle("repetitive-parent").unwrap();
        parent.sync_clock(now).unwrap();
        parent.set_repetition_interval_days_opt(Some(7)).unwrap();
        let fixed = parent.create_as_last_child(crate::test_support::new_task_attr("fixed"));
        fixed.set_start_time(fixed_start).unwrap();
        fixed.set_estimated_work_seconds(60 * 60).unwrap();
        fixed.set_fixed_start(true).unwrap();
        let candidate = pending_task(
            "candidate",
            now,
            now + Duration::days(2),
            candidate_minutes,
            1,
        );
        candidate
            .set_start_time(Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap())
            .unwrap();
        let original_pending_until = candidate.get_pending_until().unwrap();
        let next = anchor(candidate.get_start_time().unwrap());
        next.set_estimated_work_seconds(20 * 60).unwrap();
        let repository = TestTaskRepository::new(vec![parent, next, candidate.clone()], now);
        let mut free_time_manager = TestFreeTimeManager::new(60);

        let result = pack_tasks(&repository, &mut free_time_manager).unwrap();

        if should_pack {
            assert_eq!(result.packed_tasks.len(), 1);
            assert_eq!(result.packed_tasks[0].task_id, candidate.get_id().unwrap());
            assert_eq!(
                result.packed_tasks[0].target_date,
                NaiveDate::from_ymd_opt(2026, 8, 11).unwrap()
            );
        } else {
            assert!(result.packed_tasks.is_empty());
            assert_eq!(result.skipped_tasks[0].task_id, candidate.get_id().unwrap());
            assert_eq!(
                candidate.get_pending_until().unwrap(),
                original_pending_until
            );
        }
    }
}

#[test]
fn pack_tasks_先行配置後の最新予定で後続taskの前倒し可否を判定する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let first = pending_task("18時間20分", now, now + Duration::days(1), 18 * 60 + 20, 9);
    let second = pending_task("後続", now, now + Duration::days(1), 30, 8);
    let original_second_pending_until = second.get_pending_until().unwrap();
    let repository = TestTaskRepository::new(vec![anchor(now), first.clone(), second.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(40 * 60);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(actual.packed_tasks[0].task_id, first.get_id().unwrap());
    assert_eq!(actual.skipped_tasks.len(), 1);
    assert_eq!(actual.skipped_tasks[0].task_id, second.get_id().unwrap());
    assert_eq!(
        second.get_pending_until().unwrap(),
        original_second_pending_until
    );
}

#[test]
fn pack_tasks_優先度がi64最小値でも前倒しする() {
    let now = fixed_now();
    let task = pending_task("最小", now, now + Duration::days(10), 30, i64::MIN);
    let repository = TestTaskRepository::new(vec![anchor(now), task.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(120);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(actual.packed_tasks[0].task_id, task.get_id().unwrap());
}

#[test]
fn pack_tasks_pending_untilを実際の配置開始時刻へ設定する() {
    let now = fixed_now();
    let blocker = crate::test_support::new_task_handle("先行").unwrap();
    blocker.sync_clock(now).unwrap();
    blocker.set_start_time(now).unwrap();
    blocker.set_estimated_work_seconds(30 * 60).unwrap();
    blocker.set_priority(10).unwrap();
    let candidate = pending_task("対象", now, now + Duration::days(10), 30, 9);
    let repository = TestTaskRepository::new(vec![blocker, candidate.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(180);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(candidate.get_start_time().unwrap(), now);
    assert_eq!(
        candidate.get_pending_until().unwrap(),
        now + Duration::minutes(30)
    );
}

#[test]
fn pack_tasks_最優先候補が収まらなければスキップして低優先度候補を詰める() {
    let now = fixed_now();
    let low = pending_task("低", now, now + Duration::days(10), 30, 1);
    let high = pending_task("高", now, now + Duration::days(10), 60, 9);
    let original_low_pending_until = low.get_pending_until().unwrap();
    let original_high_revision = high.get_persistent_mutation_revision().unwrap();
    let repository = TestTaskRepository::new(vec![anchor(now), low.clone(), high.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(60);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(actual.packed_tasks[0].task_id, low.get_id().unwrap());
    assert_eq!(actual.skipped_tasks.len(), 1);
    assert_eq!(actual.skipped_tasks[0].task_id, high.get_id().unwrap());
    assert!(low.get_pending_until().unwrap() < original_low_pending_until);
    assert_eq!(
        high.get_persistent_mutation_revision().unwrap(),
        original_high_revision
    );
}

#[test]
fn pack_tasks_7日合計には収まっても単一日の余差に収まらなければスキップする() {
    let now = fixed_now();
    let task = pending_task("長い", now, now + Duration::days(10), 60, 9);
    let repository = TestTaskRepository::new(vec![anchor(now), task.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(60);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert!(actual.packed_tasks.is_empty());
    assert_eq!(actual.skipped_tasks.len(), 1);
    assert_eq!(actual.skipped_tasks[0].task_id, task.get_id().unwrap());
}

#[test]
fn pack_tasks_対象期間は06時区切りの今日から7日間とする() {
    let now = Local.with_ymd_and_hms(2026, 8, 12, 1, 0, 0).unwrap();
    let task = pending_task("対象", now, now + Duration::days(10), 30, 9);
    task.set_start_time(Local.with_ymd_and_hms(2026, 8, 17, 6, 0, 0).unwrap())
        .unwrap();
    let repository = TestTaskRepository::new(
        vec![anchor(task.get_start_time().unwrap()), task.clone()],
        now,
    );
    let mut free_time_manager = TestFreeTimeManager::new(60);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(
        actual.packed_tasks[0].target_date,
        NaiveDate::from_ymd_opt(2026, 8, 17).unwrap()
    );
}

#[test]
fn pack_tasks_8日目から着手可能なtaskは対象外にする() {
    let now = Local.with_ymd_and_hms(2026, 8, 12, 1, 0, 0).unwrap();
    let task = pending_task("対象外", now, now + Duration::days(10), 30, 9);
    task.set_start_time(Local.with_ymd_and_hms(2026, 8, 18, 6, 0, 0).unwrap())
        .unwrap();
    let repository = TestTaskRepository::new(vec![anchor(now), task], now);
    let mut free_time_manager = TestFreeTimeManager::new(60);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert!(actual.packed_tasks.is_empty());
    assert!(actual.skipped_tasks.is_empty());
}

#[test]
fn pack_tasks_締切と依存と反復設定を変更しない() {
    let now = fixed_now();
    let task = pending_task("対象", now, now + Duration::days(10), 30, 9);
    let deadline = now + Duration::days(20);
    task.set_repetition_interval_days_opt(Some(7)).unwrap();
    task.set_repetition_deadline_time_opt(Some(deadline.time()))
        .unwrap();
    let repository = TestTaskRepository::new(vec![anchor(now), task.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(120);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert!(actual.packed_tasks.is_empty());
    assert_eq!(task.get_deadline_time_opt().unwrap(), None);
    assert_eq!(
        task.get_repetition_deadline_time_opt().unwrap(),
        Some(deadline.time())
    );
    assert_eq!(task.get_repetition_interval_days_opt().unwrap(), Some(7));
    assert!(task.get_children().unwrap().is_empty());
}

#[test]
fn pack_tasks_atomicは初期予定枠に行動不能時間が重なれば同日後刻へ前倒しする() {
    let now = fixed_now();
    let task = pending_task("atomic", now, now + Duration::days(10), 60, 9);
    task.set_atomic(true).unwrap();
    let repository = TestTaskRepository::new(vec![anchor(now), task.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::with_blocked_interval(
        180,
        now + Duration::minutes(30),
        now + Duration::minutes(90),
    );

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(
        actual.packed_tasks[0].target_date,
        NaiveDate::from_ymd_opt(2026, 8, 11).unwrap()
    );
    assert_eq!(
        task.get_pending_until().unwrap(),
        now + Duration::minutes(90)
    );
}

#[test]
fn pack_tasks_atomicは同日後刻の連続空き枠へ前倒しする() {
    let now = fixed_now();
    let task = pending_task("atomic", now, now + Duration::days(10), 60, 9);
    task.set_atomic(true).unwrap();
    let repository = TestTaskRepository::new(vec![anchor(now), task.clone()], now);
    let mut free_time_manager =
        TestFreeTimeManager::with_blocked_interval(180, now, now + Duration::hours(1));

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(
        actual.packed_tasks[0].target_date,
        NaiveDate::from_ymd_opt(2026, 8, 11).unwrap()
    );
    assert_eq!(task.get_pending_until().unwrap(), now + Duration::hours(1));
}

#[test]
fn pack_tasks_atomicは初日に連続空き枠がなければ翌日へ前倒しする() {
    let now = fixed_now();
    let task = pending_task("atomic", now, now + Duration::days(10), 60, 9);
    task.set_atomic(true).unwrap();
    let repository = TestTaskRepository::new(
        vec![anchor(now), anchor(now + Duration::days(1)), task.clone()],
        now,
    );
    let mut free_time_manager = TestFreeTimeManager::with_blocked_interval(
        180,
        now,
        Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap(),
    );

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(
        actual.packed_tasks[0].target_date,
        NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()
    );
}

#[test]
fn pack_tasks_atomicは残作業に秒端数があっても空き枠へ前倒しする() {
    let now = fixed_now();
    let task = pending_task("atomic", now, now + Duration::days(10), 30, 9);
    task.set_actual_work_seconds(1).unwrap();
    task.set_atomic(true).unwrap();
    let repository = TestTaskRepository::new(vec![anchor(now), task.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(60);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(actual.packed_tasks[0].work_seconds, 30 * 60 - 1);
    assert_eq!(task.get_pending_until().unwrap(), now);
}

#[test]
fn pack_tasks_atomicに連続空き枠がなければスキップして次のtaskを詰める() {
    let now = fixed_now();
    let atomic = pending_task("atomic", now, now + Duration::days(10), 60, 9);
    atomic.set_atomic(true).unwrap();
    let next = pending_task("次", now, now + Duration::days(10), 30, 8);
    let repository = TestTaskRepository::new(vec![anchor(now), atomic.clone(), next.clone()], now);
    let mut free_time_manager =
        TestFreeTimeManager::with_blocked_interval(180, now, now + Duration::days(7));

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.skipped_tasks.len(), 1);
    assert_eq!(actual.skipped_tasks[0].task_id, atomic.get_id().unwrap());
    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(actual.packed_tasks[0].task_id, next.get_id().unwrap());
}

#[test]
fn pack_tasks_複数taskをスキップして収まる次のtaskを詰める() {
    let now = fixed_now();
    let first = pending_task("1", now, now + Duration::days(10), 60, 9);
    let second = pending_task("2", now, now + Duration::days(10), 60, 8);
    let third = pending_task("3", now, now + Duration::days(10), 30, 7);
    let repository = TestTaskRepository::new(
        vec![anchor(now), first.clone(), second.clone(), third.clone()],
        now,
    );
    let mut free_time_manager = TestFreeTimeManager::new(60);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(
        actual
            .skipped_tasks
            .iter()
            .map(|skipped| skipped.task_id)
            .collect::<Vec<_>>(),
        vec![first.get_id().unwrap(), second.get_id().unwrap()]
    );
    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(actual.packed_tasks[0].task_id, third.get_id().unwrap());
}

#[test]
fn pack_tasks_相手待ちや着手可能日が期間外のtaskは候補にしない() {
    let now = fixed_now();
    let waiting = pending_task("待ち", now, now + Duration::days(10), 30, 9);
    waiting.set_is_on_other_side(true).unwrap();
    let future = pending_task("未来", now, now + Duration::days(10), 30, 8);
    future.set_start_time(now + Duration::days(8)).unwrap();
    let repository = TestTaskRepository::new(vec![anchor(now), waiting, future], now);
    let mut free_time_manager = TestFreeTimeManager::new(120);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert!(actual.packed_tasks.is_empty());
    assert!(actual.skipped_tasks.is_empty());
}

#[test]
fn pack_tasks_親を前倒しし完了済みと残作業0は除外する() {
    let now = fixed_now();
    let parent = pending_task("親", now, now + Duration::days(10), 30, 9);
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("子"));
    child.set_start_time(now).unwrap();
    child.sync_clock(now).unwrap();
    let done = pending_task("完了", now, now + Duration::days(10), 30, 8);
    done.set_orig_status(Status::Done).unwrap();
    let zero = pending_task("ゼロ", now, now + Duration::days(10), 0, 7);
    let repository = TestTaskRepository::new(vec![parent, done, zero], now);
    let mut free_time_manager = TestFreeTimeManager::new(120);

    let actual = pack_tasks(&repository, &mut free_time_manager).unwrap();

    assert_eq!(actual.packed_tasks.len(), 1);
    assert_eq!(actual.packed_tasks[0].name, "親");
    assert!(actual.skipped_tasks.is_empty());
}

#[test]
fn pack_tasks_候補の親の日時が範囲外なら葉を変更せずエラーを返す() {
    let now = fixed_now();
    let parent = pending_task("親", now, now + Duration::days(10), 30, 1);
    let out_of_range_start = DateTime::<Local>::from_naive_utc_and_offset(
        NaiveDate::MIN.and_hms_opt(5, 59, 0).unwrap(),
        FixedOffset::east_opt(0).unwrap(),
    );
    parent.set_start_time(out_of_range_start).unwrap();
    let child = parent.create_as_last_child(crate::test_support::new_task_attr("子"));
    child.sync_clock(now).unwrap();
    child.set_start_time(now).unwrap();
    child.set_estimated_work_seconds(30 * 60).unwrap();

    let leaf = pending_task("正常な葉", now, now + Duration::days(10), 30, 9);
    let repository = TestTaskRepository::new(vec![parent, leaf.clone()], now);
    let mut free_time_manager = TestFreeTimeManager::new(120);

    let old = leaf.get_pending_until().unwrap();
    assert!(matches!(
        pack_tasks(&repository, &mut free_time_manager),
        Err(ApplicationError::LogicalDateOutOfRange { .. })
    ));
    assert_eq!(leaf.get_pending_until().unwrap(), old);
}

#[test]
fn fill_leewayは今日から指定日まで順に再計算しゼロになる候補を避ける() {
    let now = fixed_now();
    let tomorrow = now + Duration::days(1);
    let later = now + Duration::days(4);
    let today_task = pending_task("当日分", now, now, 10, 1);
    let next_task = pending_task("翌日分", now, tomorrow, 10, 1);
    next_task.set_start_time(tomorrow).unwrap();
    let exact = pending_task("余差と同量", now, later, 60, 1);
    let first = pending_task("当日候補", now, later, 58, 1);
    let second = pending_task("翌日候補", now, later, 57, 1);
    let repository = TestTaskRepository::new(
        vec![
            today_task,
            next_task,
            exact.clone(),
            first.clone(),
            second.clone(),
        ],
        now,
    );
    let mut free = TestFreeTimeManager::new(100);
    let plan = fill_leeway::simulate(
        &repository,
        &mut free,
        tomorrow.date_naive(),
        END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();
    assert_eq!(plan.moves.len(), 2, "{:?}", plan.moves);
    assert_eq!(plan.moves[0].task_id, first.get_id().unwrap());
    assert_eq!(plan.moves[0].target_date, now.date_naive());
    assert_eq!(plan.moves[1].task_id, second.get_id().unwrap());
    assert_eq!(plan.moves[1].target_date, tomorrow.date_naive());
    assert_eq!(exact.get_pending_until().unwrap(), later);
    for day in [now.date_naive(), tomorrow.date_naive()] {
        assert!(plan.before[&day] < plan.after[&day]);
        assert!(plan.after[&day] < 0);
    }
}

#[test]
fn fill_leewayは余差累が非負なら移動せず範囲外を拒否する() {
    let now = fixed_now();
    for minutes in [80, 120] {
        let candidate = pending_task("候補", now, now + Duration::days(1), 5, 1);
        let repo = TestTaskRepository::new(
            vec![pending_task("既存作業", now, now, minutes, 1), candidate],
            now,
        );
        let mut free = TestFreeTimeManager::new(100);
        let plan = fill_leeway::simulate(
            &repo,
            &mut free,
            now.date_naive(),
            END_OF_DAY_OFFSET_MINUTES,
        )
        .unwrap();
        assert!(plan.moves.is_empty());
        assert_eq!(plan.before, plan.after);
        for offset in [-1, 28] {
            assert!(matches!(
                fill_leeway::simulate(
                    &repo,
                    &mut free,
                    now.date_naive() + Duration::days(offset),
                    END_OF_DAY_OFFSET_MINUTES
                ),
                Err(ApplicationError::InvalidInput {
                    field: "dist_date",
                    ..
                })
            ));
        }
    }
}

#[test]
fn fill_leewayは近い日の単発を使い切ってから次の日を探す() {
    let now = fixed_now();
    let tomorrow = now + Duration::days(1);
    let tasks = vec![
        pending_task("既存", now, now, 8, 1),
        pending_task("翌日短", now, tomorrow, 5, 1),
        pending_task("翌日長", now, tomorrow + Duration::hours(1), 10, 1),
        pending_task("翌々日", now, now + Duration::days(2), 45, 1),
        pending_task("遠方", now, now + Duration::days(10), 60, 9),
    ];
    let repo = TestTaskRepository::new(tasks, now);
    let plan = fill_leeway::simulate(
        &repo,
        &mut TestFreeTimeManager::new(100),
        now.date_naive(),
        END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();
    assert_eq!(
        plan.moves
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["翌日長", "翌日短", "翌々日"]
    );
}

#[test]
fn fill_leewayは翌日の移動で生じた余裕を翌々日から補う() {
    let now = fixed_now();
    let tomorrow = now + Duration::days(1);
    let anchor = pending_task("翌日確定", now, tomorrow, 48, 1);
    anchor.set_start_time(tomorrow).unwrap();
    let tasks = vec![
        pending_task("当日確定", now, now, 48, 1),
        anchor,
        pending_task("翌日候補", now, tomorrow, 20, 1),
        pending_task("翌々日候補", now, now + Duration::days(2), 21, 1),
    ];
    let plan = fill_leeway::simulate(
        &TestTaskRepository::new(tasks, now),
        &mut TestFreeTimeManager::new(100),
        tomorrow.date_naive(),
        END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();
    assert_eq!(
        plan.moves
            .iter()
            .map(|m| (m.name.as_str(), m.target_date))
            .collect::<Vec<_>>(),
        [
            ("翌日候補", now.date_naive()),
            ("翌々日候補", tomorrow.date_naive())
        ]
    );
}

#[test]
fn fill_leewayは反復の実在回とその子孫を飛ばし単発だけを動かす() {
    let now = fixed_now();
    let tomorrow = now + Duration::days(1);
    for nested in [false, true] {
        let parent = crate::test_support::new_task_handle("反復親").unwrap();
        parent.sync_clock(now).unwrap();
        parent.set_repetition_interval_days_opt(Some(7)).unwrap();
        let occurrence = parent
            .create_child(crate::test_support::new_task_attr("実在回"))
            .unwrap();
        occurrence.set_start_time(now).unwrap();
        occurrence.sync_clock(now).unwrap();
        let leaf = if nested {
            occurrence
                .create_child(crate::test_support::new_task_attr("子作業"))
                .unwrap()
        } else {
            occurrence
        };
        leaf.set_start_time(now).unwrap();
        leaf.set_estimated_work_seconds(1200).unwrap();
        leaf.set_pending_until(tomorrow).unwrap();
        leaf.set_orig_status(Status::Pending).unwrap();
        leaf.sync_clock(now).unwrap();
        let tasks = vec![
            parent,
            pending_task("既存", now, now, 10, 1),
            pending_task("単発", now, now + Duration::days(2), 10, 1),
        ];
        let plan = fill_leeway::simulate(
            &TestTaskRepository::new(tasks, now),
            &mut TestFreeTimeManager::new(100),
            now.date_naive(),
            END_OF_DAY_OFFSET_MINUTES,
        )
        .unwrap();
        assert_eq!(leaf.get_pending_until().unwrap(), tomorrow);
        assert_eq!(plan.moves.len(), 1);
        assert_eq!(plan.moves[0].name, "単発");
    }
}

#[test]
fn fill_leewayは前倒しで空になった翌日も補充する() {
    let now = fixed_now();
    let tomorrow = now + Duration::days(1);
    let tasks = vec![
        pending_task("当日分", now, now, 48, 1),
        pending_task("翌日唯一", now, tomorrow, 20, 1),
        pending_task("補充候補", now, now + Duration::days(2), 40, 1),
    ];
    let plan = fill_leeway::simulate(
        &TestTaskRepository::new(tasks, now),
        &mut TestFreeTimeManager::new(100),
        tomorrow.date_naive(),
        END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();
    assert_eq!(plan.moves.len(), 2);
    assert_eq!(plan.moves[1].target_date, tomorrow.date_naive());
    assert!(plan.after[&tomorrow.date_naive()] < 0);
}

#[test]
fn pack_tasksは遠い高優先度より近い単発を選ぶ() {
    let now = fixed_now();
    let anchor = pending_task("当日", now, now, 10, 1);
    let near = pending_task("翌日", now, now + Duration::days(1), 15, 1);
    let far = pending_task("遠方", now, now + Duration::days(10), 55, 99);
    let repo = TestTaskRepository::new(vec![anchor, near.clone(), far], now);
    let result = pack_tasks(&repo, &mut TestFreeTimeManager::new(100)).unwrap();
    assert_eq!(result.packed_tasks[0].task_id, near.get_id().unwrap());
}
