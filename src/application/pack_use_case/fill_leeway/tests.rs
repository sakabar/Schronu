use super::*;
use crate::application::daily_capacity::try_logical_date_start;
use crate::application::schedule_use_case::get_schedule;
use crate::test_support::{
    new_task_attr, new_task_handle, TestFreeTimeManager, TestTaskRepository,
};
use chrono::TimeZone;

fn fixture(
    parent_minutes: i64,
    child_minutes: i64,
) -> (TestTaskRepository, TaskHandle, TaskHandle, DateTime<Local>) {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let source = try_logical_date_start(now.date_naive().succ_opt().unwrap()).unwrap();
    let anchor = new_task_handle("当日分").unwrap();
    let parent = new_task_handle("後続作業").unwrap();
    let child = parent.create_child(new_task_attr("先行作業")).unwrap();
    for (task, minutes) in [
        (&anchor, 10),
        (&parent, parent_minutes),
        (&child, child_minutes),
    ] {
        task.set_start_time(now).unwrap();
        task.set_estimated_work_seconds(minutes * 60).unwrap();
        task.sync_clock(now).unwrap();
    }
    child.set_pending_until(source).unwrap();
    child.set_orig_status(Status::Pending).unwrap();
    (
        TestTaskRepository::new(vec![anchor, parent.clone()], now),
        parent,
        child,
        source,
    )
}

fn preview(repo: &TestTaskRepository, free: &mut TestFreeTimeManager) -> Plan {
    simulate(
        repo,
        free,
        repo.get_last_synced_time().date_naive(),
        END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap()
}

#[test]
fn fill_leewayはゼロまたは超過の場合だけ直接の親を元の日の空きまで保留する() {
    for minutes in [10, 40, 60] {
        let (repo, parent, child, source) = fixture(minutes, 20);
        let available = source + Duration::minutes(30);
        let plan = preview(
            &repo,
            &mut TestFreeTimeManager::with_blocked_interval(100, source, available),
        );
        assert_eq!(plan.moves.len(), 1, "parent minutes={minutes}");
        assert_eq!(plan.moves[0].task_id, child.get_id().unwrap());
        if minutes == 10 {
            assert_eq!(parent.get_orig_status().unwrap(), Status::Todo);
        } else {
            assert_eq!(parent.get_orig_status().unwrap(), Status::Pending);
            assert_eq!(parent.get_pending_until().unwrap(), available);
        }
    }
}

#[test]
fn fill_leewayは親を保留してもゼロなら親子の状態を復元する() {
    let (repo, parent, child, source) = fixture(30, 60);
    let old = parent.get_pending_until().unwrap();
    let plan = preview(&repo, &mut TestFreeTimeManager::new(100));
    assert!(plan.moves.is_empty());
    assert_eq!(parent.get_orig_status().unwrap(), Status::Todo);
    assert_eq!(parent.get_pending_until().unwrap(), old);
    assert_eq!(child.get_pending_until().unwrap(), source);
    assert_eq!(plan.before, plan.after);
}

#[test]
fn fill_leewayは親の保留先が翌日にずれる場合に棄却する() {
    let (repo, parent, child, source) = fixture(60, 20);
    let plan = preview(
        &repo,
        &mut TestFreeTimeManager::with_blocked_interval(100, source, source + Duration::days(1)),
    );
    assert!(plan.moves.is_empty());
    assert_eq!(parent.get_orig_status().unwrap(), Status::Todo);
    assert_eq!(child.get_pending_until().unwrap(), source);
}

#[test]
fn fill_leewayは親の固定開始と締切と既存保留を尊重する() {
    for case in ["fixed", "deadline", "pending", "done"] {
        let (repo, parent, child, source) = fixture(60, 20);
        match case {
            "fixed" => parent.set_fixed_start(true).unwrap(),
            "deadline" => parent
                .set_deadline_time_opt(Some(source + Duration::minutes(30)))
                .unwrap(),
            "pending" => parent
                .set_pending_state(Status::Pending, source + Duration::hours(2))
                .unwrap(),
            _ => parent.set_orig_status(Status::Done).unwrap(),
        }
        let status = parent.get_orig_status().unwrap();
        let until = parent.get_pending_until().unwrap();
        let change = defer_parent(
            &child,
            source.date_naive(),
            repo.get_last_synced_time(),
            &mut TestFreeTimeManager::new(100),
            END_OF_DAY_OFFSET_MINUTES,
        )
        .unwrap();
        assert!(change.is_none(), "{case}");
        assert_eq!(parent.get_orig_status().unwrap(), status);
        assert_eq!(parent.get_pending_until().unwrap(), until);
    }
}

#[test]
fn fill_leewayは同じ親の葉を順に採用して親の保留を一度だけ記録する() {
    let (repo, parent, child, source) = fixture(60, 20);
    let sibling = parent.create_child(new_task_attr("追加作業")).unwrap();
    let now = repo.get_last_synced_time();
    sibling.set_start_time(now).unwrap();
    sibling.set_estimated_work_seconds(600).unwrap();
    sibling.sync_clock(now).unwrap();
    sibling.set_pending_state(Status::Pending, source).unwrap();
    let plan = preview(&repo, &mut TestFreeTimeManager::new(100));
    assert_eq!(plan.moves.len(), 2);
    assert_eq!(plan.moves[0].task_id, child.get_id().unwrap());
    assert_eq!(plan.parent_deferrals.len(), 1);
    assert_eq!(
        plan.parent_deferrals[&sibling.get_id().unwrap()].task_id,
        parent.get_id().unwrap()
    );
    assert_eq!(parent.get_pending_until().unwrap(), source);
}

#[test]
fn fill_leewayは棄却時に先行採用した兄弟の前倒しを維持する() {
    let (repo, parent, child, source) = fixture(60, 40);
    let sibling = parent.create_child(new_task_attr("残り枠と同量")).unwrap();
    let now = repo.get_last_synced_time();
    sibling.set_start_time(now).unwrap();
    sibling.set_estimated_work_seconds(1200).unwrap();
    sibling.sync_clock(now).unwrap();
    sibling.set_pending_state(Status::Pending, source).unwrap();
    let plan = preview(&repo, &mut TestFreeTimeManager::new(100));
    assert_eq!(plan.moves.len(), 1);
    assert_eq!(plan.moves[0].task_id, child.get_id().unwrap());
    assert_eq!(sibling.get_pending_until().unwrap(), source);
    assert_eq!(parent.get_orig_status().unwrap(), Status::Todo);
    assert!(plan.parent_deferrals.is_empty());
}

#[test]
fn fill_leewayは近い親を遠い葉より優先し全ての子の終了を待つ() {
    for blocked in [false, true] {
        let (mut repo, parent, child, source) = fixture(20, 5);
        let now = repo.get_last_synced_time();
        child.set_orig_status(Status::Todo).unwrap();
        let sibling = parent.create_child(new_task_attr("先行作業二")).unwrap();
        sibling
            .set_start_time(if blocked {
                source
            } else {
                now + Duration::minutes(30)
            })
            .unwrap();
        sibling.set_estimated_work_seconds(300).unwrap();
        sibling.sync_clock(now).unwrap();
        parent
            .set_pending_state(Status::Pending, source + Duration::hours(2))
            .unwrap();
        let far = new_task_handle("遠い単発").unwrap();
        far.set_start_time(now).unwrap();
        far.set_estimated_work_seconds(45 * 60).unwrap();
        far.set_pending_state(Status::Pending, source + Duration::days(3))
            .unwrap();
        far.sync_clock(now).unwrap();
        repo.start_new_project(far.clone()).unwrap();
        let plan = preview(&repo, &mut TestFreeTimeManager::new(100));
        assert_eq!(plan.moves.len(), 1);
        if blocked {
            assert_eq!(plan.moves[0].task_id, far.get_id().unwrap());
            assert_eq!(
                parent.get_pending_until().unwrap(),
                source + Duration::hours(2)
            );
        } else {
            assert_eq!(plan.moves[0].task_id, parent.get_id().unwrap());
            let schedule = get_schedule(&repo).unwrap();
            let start = schedule
                .iter()
                .find(|s| s.actual_task_id() == Some(parent.get_id().unwrap()))
                .unwrap()
                .scheduled_start;
            for earlier in [child, sibling] {
                assert_ne!(earlier.get_status().unwrap(), Status::Done);
                assert!(
                    schedule
                        .iter()
                        .filter(|s| s.actual_task_id() == Some(earlier.get_id().unwrap()))
                        .map(|s| s.scheduled_end)
                        .max()
                        .unwrap()
                        <= start
                );
            }
        }
    }
}

#[test]
fn fill_leewayは三段の単発を順に前倒しし中段の親も保留できる() {
    for last_minutes in [10, 60] {
        let (repo, last, middle, source) = fixture(last_minutes, 15);
        let now = repo.get_last_synced_time();
        let first = middle.create_child(new_task_attr("第一段")).unwrap();
        first.set_start_time(now).unwrap();
        first.set_estimated_work_seconds(600).unwrap();
        first.set_pending_state(Status::Pending, source).unwrap();
        first.sync_clock(now).unwrap();
        middle
            .set_pending_until(source + Duration::days(1))
            .unwrap();
        if last_minutes == 10 {
            last.set_pending_state(Status::Pending, source + Duration::days(2))
                .unwrap();
        }
        let plan = preview(&repo, &mut TestFreeTimeManager::new(100));
        let ids = plan.moves.iter().map(|m| m.task_id).collect::<Vec<_>>();
        let mut expected = vec![first.get_id().unwrap(), middle.get_id().unwrap()];
        if last_minutes == 10 {
            expected.push(last.get_id().unwrap());
        } else {
            assert_eq!(
                plan.parent_deferrals[&middle.get_id().unwrap()].task_id,
                last.get_id().unwrap()
            );
        }
        assert_eq!(ids, expected);
    }
}

#[test]
fn 前倒しと親保留は後と同じ状態を一件ずつ反映する() {
    use crate::application::task_use_case::defer_task;

    let (repo, parent, child, source) = fixture(60, 20);
    let now = repo.get_last_synced_time();
    let revision = parent.get_persistent_mutation_revision().unwrap();
    let plan = plan(
        &repo,
        &mut TestFreeTimeManager::new(100),
        now.date_naive(),
        END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();
    assert_eq!(plan.moves.len(), 1);
    assert_eq!(plan.parent_deferrals.len(), 1);
    assert_eq!(parent.get_persistent_mutation_revision().unwrap(), revision);
    assert_eq!(child.get_pending_until().unwrap(), source);
    assert_eq!(parent.get_orig_status().unwrap(), Status::Todo);
    apply(&repo, &plan).unwrap();

    let (mut direct, direct_parent, direct_child, _) = fixture(60, 20);
    let direct_revision = direct_parent.get_persistent_mutation_revision().unwrap();
    for (actual, expected) in [(&child, &direct_child), (&parent, &direct_parent)] {
        let until = actual.get_pending_until().unwrap();
        defer_task(&mut direct, expected.get_id().unwrap(), until).unwrap();
        assert_eq!(
            actual.get_orig_status().unwrap(),
            expected.get_orig_status().unwrap()
        );
        assert_eq!(actual.get_status().unwrap(), expected.get_status().unwrap());
        assert_eq!(until, expected.get_pending_until().unwrap());
        assert_eq!(
            actual.get_start_time().unwrap(),
            expected.get_start_time().unwrap()
        );
    }
    assert_eq!(parent.get_pending_until().unwrap(), source);
    assert_eq!(
        parent.get_persistent_mutation_revision().unwrap() - revision,
        2
    );
    assert_eq!(
        direct_parent.get_persistent_mutation_revision().unwrap() - direct_revision,
        2
    );
}
