use super::*;
use crate::application::schedule_use_case::get_schedule;
use crate::test_support::{new_task_handle_at, TestTaskRepository};

fn at(day: u32, hour: u32) -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 8, day, hour, 0, 0).unwrap()
}

fn repository_with(projects: Vec<TaskHandle>) -> TestTaskRepository {
    let now = at(14, 12);
    let mut repository = TestTaskRepository::new(projects, now);
    repository.sync_clock(now).unwrap();
    repository
}

fn run(repository: &mut TestTaskRepository, command: &str) {
    let now = repository.get_last_synced_time();
    execute(
        &mut TestWriter::new_for_pipe(),
        repository,
        &mut TestFreeTimeManager::default(),
        &mut None,
        &now,
        command,
    )
    .unwrap();
}

fn scheduled_starts(repository: &TestTaskRepository, task: &TaskHandle) -> Vec<DateTime<Local>> {
    let id = task.get_id().unwrap();
    get_schedule(repository)
        .unwrap()
        .into_iter()
        .filter(|segment| segment.actual_task_id() == Some(id))
        .map(|segment| segment.scheduled_start)
        .collect()
}

#[test]
fn 空と集は優先度で午後に配置されたタスクも一度で処理する() {
    let high = new_task_handle_at("高優先度", at(15, 9)).unwrap();
    high.set_priority(1).unwrap();
    high.set_estimated_work_seconds(5 * 3600).unwrap();
    let low = new_task_handle_at("低優先度", at(15, 9)).unwrap();
    let mut repository = repository_with(vec![high.clone(), low.clone()]);
    assert_eq!(scheduled_starts(&repository, &low), [at(15, 14)]);

    run(&mut repository, "空 13:00 明");
    for task in [&high, &low] {
        assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
        assert_eq!(task.get_pending_until().unwrap(), at(15, 13));
        assert_eq!(task.get_start_time().unwrap(), at(15, 9));
    }
    assert_eq!(scheduled_starts(&repository, &low), [at(15, 18)]);

    run(&mut repository, "集 13:00 明");
    for task in [&high, &low] {
        assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
        assert_eq!(task.get_pending_until().unwrap(), at(15, 6));
        assert_eq!(task.get_start_time().unwrap(), at(15, 9));
    }
}

#[test]
fn 空と集は終点開始のtodoと終点後にしか着手できないpendingを維持する() {
    for (start, until) in [(13, None), (15, Some(12)), (9, Some(15))] {
        let task = new_task_handle_at("着手可能時刻の境界", at(15, start)).unwrap();
        if let Some(hour) = until {
            task.set_orig_status(Status::Pending).unwrap();
            task.set_pending_until(at(15, hour)).unwrap();
        }
        let mut repository = repository_with(vec![task.clone()]);
        let before = task.snapshot().unwrap();

        for command in ["gather 13:00 8/15", "clear 13:00 8/15"] {
            run(&mut repository, command);
            assert_eq!(
                task.get_pending_until().unwrap(),
                *before.attr().get_pending_until(),
                "{command} start={start}"
            );
            assert_eq!(task.snapshot().unwrap(), before, "{command}");
            assert_eq!(task.get_start_time().unwrap(), at(15, start));
        }
    }
}

#[test]
fn 空と集は前日からの分割タスクを含め指定日に予定のないタスクを除く() {
    let previous = new_task_handle_at("前日だけの予定", at(14, 12)).unwrap();
    previous.set_orig_status(Status::Pending).unwrap();
    previous.set_pending_until(at(14, 13)).unwrap();
    let split = new_task_handle_at("日をまたぐ分割対象", at(15, 5)).unwrap();
    split.set_estimated_work_seconds(3 * 3600).unwrap();
    split.set_orig_status(Status::Pending).unwrap();
    split.set_pending_until(at(15, 5)).unwrap();
    let mut projects = vec![previous.clone(), split.clone()];
    for hour in [6, 8] {
        let fixed = new_task_handle_at("分割用の固定予定", at(15, hour)).unwrap();
        fixed.set_fixed_start(true).unwrap();
        fixed.set_estimated_work_seconds(3600).unwrap();
        projects.push(fixed);
    }
    let mut repository = repository_with(projects);
    let before = previous.snapshot().unwrap();
    assert_eq!(
        scheduled_starts(&repository, &split),
        [at(15, 5), at(15, 7), at(15, 9)]
    );

    for (command, expected) in [("空 13:00 明", at(15, 13)), ("集 13:00 明", at(15, 6))] {
        run(&mut repository, command);
        assert_eq!(split.get_pending_until().unwrap(), expected);
        assert_eq!(split.get_start_time().unwrap(), at(15, 5));
        assert_eq!(previous.snapshot().unwrap(), before);
    }
}
