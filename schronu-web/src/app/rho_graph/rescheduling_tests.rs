use crate::app::offline_rho_view::SavedRhoView;
use crate::client::offline::tests::{family, TASK};
use dioxus::prelude::*;
use schronu_shared::rho::{RhoHistory, RhoPlanSegment, RhoTaskPlan};
use std::rc::Rc;

use super::series::Series;
use crate::client::rho_activity::RhoActivity;
use crate::client::work_sessions::WorkSession;
use schronu_shared::rho::RhoReservation;

#[test]
fn オンラインと保存表示で予定後に残った計測タスクを予測で消化する() {
    let day: chrono::NaiveDate = "2026-11-17".parse().unwrap();
    let start = chrono::DateTime::parse_from_rfc3339("2026-11-17T06:00:00+09:00")
        .unwrap()
        .timestamp();
    let mut state = family();
    state.start(TASK, (start + 4 * 3600 + 1800) * 1000).unwrap();
    state.sessions[0].estimated_work_seconds_at_start = 3600;
    state.sessions[0].actual_work_seconds_at_start = 0;
    let report = RhoHistory {
        start,
        end: start + 18 * 3600 + 1800,
        observed: start + 4 * 3600,
        today: true,
        last_selectable_date: day.to_string(),
        reservations: None,
        forecast: vec![RhoPlanSegment {
            start: start + 4 * 3600,
            end: start + 5 * 3600,
            work: 3600,
            repetitive: false,
        }],
        completed: vec![],
        tasks: [(
            TASK.into(),
            RhoTaskPlan {
                work: 3600,
                repetitive: false,
                segments: vec![0],
            },
        )]
        .into(),
        one: 3600,
        repeat: 0,
        unfinished_count: 1,
        free_minutes: vec![true; 18 * 60 + 30],
    };
    // Exercise the persisted metadata through the offline product view.
    let mut value = serde_json::to_value(report).unwrap();
    value["reservations"] = serde_json::json!([{
        "task_id": TASK, "fixed": false,
        "plan": { "start": start + 4 * 3600, "end": start + 5 * 3600,
            "work": 3600, "repetitive": false }
    }]);
    state
        .bundle
        .rho_days
        .insert(day, serde_json::from_value(value).unwrap());
    let now = start + 5 * 3600 + 600;
    let online_report = state.bundle.rho_days[&day].clone();
    let online_activity = RhoActivity {
        sessions: vec![(state.sessions[0].clone(), now)],
        ..Default::default()
    };
    let mut online = VirtualDom::new_with_props(
        |(report, activity): (RhoHistory, RhoActivity)| {
            rsx! {
                crate::app::rho_view::RhoView {
                    state: crate::client::state::RhoViewState {
                        day: "2026-11-17".parse().unwrap(),
                        last_date: "2026-11-17".parse().unwrap(),
                        report: Some(report),
                        activity,
                        loading: false,
                        error: None,
                    },
                    navigation: rsx! {},
                }
            }
        },
        (online_report, online_activity),
    );
    online.rebuild_in_place();
    let html = dioxus::ssr::render(&online);
    assert!(html.contains(">⓪11:30<"), "{html}");
    let mut dom = VirtualDom::new_with_props(
        |(state, day, now): (
            Rc<crate::client::offline::OfflineState>,
            chrono::NaiveDate,
            i64,
        )| {
            rsx! { SavedRhoView { state, day, now_ms: now * 1000, on_select: |_| {} } }
        },
        (Rc::new(state), day, now),
    );
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains(">⓪11:30<"), "{html}");
}

fn report(reservations: &[(&str, bool, i64, i64, i64, bool)]) -> RhoHistory {
    let mut report = RhoHistory {
        start: 0,
        end: 1200,
        observed: 0,
        one: 0,
        repeat: 0,
        reservations: Some(Vec::new()),
        free_minutes: vec![true; 20],
        ..super::tests::fixture()
    };
    for &(id, fixed, start, end, work, repetitive) in reservations {
        let plan = RhoPlanSegment {
            start,
            end,
            work,
            repetitive,
        };
        let task = report
            .tasks
            .entry(id.into())
            .or_insert_with(|| RhoTaskPlan {
                work: 0,
                repetitive,
                segments: Vec::new(),
            });
        task.work += work;
        task.segments.push(report.forecast.len());
        report.forecast.push(plan.clone());
        report.reservations.as_mut().unwrap().push(RhoReservation {
            task_id: Some(id.into()),
            fixed,
            plan,
        });
        if repetitive {
            report.repeat += work;
        } else {
            report.one += work;
        }
    }
    report.unfinished_count = report.tasks.len();
    report
}

fn activity(sessions: &[(&str, i64, i64)], now: i64) -> RhoActivity {
    RhoActivity {
        sessions: sessions
            .iter()
            .map(|&(id, start, estimate)| {
                (
                    WorkSession {
                        task_id: id.into(),
                        task_name: "measured allocation".into(),
                        started_at_epoch_ms: start * 1000,
                        estimated_work_seconds_at_start: estimate,
                        actual_work_seconds_at_start: 0,
                        estimate_success_percentage: None,
                        buffer_credit_start_epoch_ms: None,
                        start_time_epoch_ms: None,
                        pending_until_epoch_ms: None,
                    },
                    now,
                )
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn 最古の開始を先頭にして他のセッションを並行消化しない() {
    let report = report(&[
        ("later", false, 0, 600, 600, false),
        ("first", false, 600, 1200, 600, true),
    ]);
    let activity = activity(&[("later", 60, 600), ("first", 0, 600)], 120);
    let series = Series::build(&report, &[], &activity);
    assert_eq!((series.at(120).one, series.at(120).repeat), (540, 480));
    assert_eq!((series.at(600).one, series.at(600).repeat), (540, 0));
    assert_eq!((series.at(1140).one, series.at(1140).repeat), (0, 0));
}

#[test]
fn 固定枠で中断して自身の作業量を消化し後続を順送りする() {
    let report = report(&[
        ("active", false, 0, 600, 600, false),
        ("fixed", true, 180, 300, 60, true),
        ("next", false, 600, 900, 300, false),
    ]);
    let activity = activity(&[("active", 0, 600)], 120);
    let series = Series::build(&report, &[], &activity);
    for (time, one, repeat) in [
        (180, 720, 60),
        (240, 720, 30),
        (300, 720, 0),
        (720, 300, 0),
        (1020, 0, 0),
    ] {
        assert_eq!(
            (series.at(time).one, series.at(time).repeat),
            (one, repeat),
            "time={time}"
        );
    }
    let mut unavailable = report.clone();
    unavailable.free_minutes[6] = false;
    let delayed = Series::build(&unavailable, &[], &activity);
    assert_eq!(delayed.at(360).one, delayed.at(420).one);
    assert_eq!(delayed.at(780).one, 300);
    assert_eq!(delayed.at(1080).one, 0);
}

#[test]
fn 計測中の固定タスクは予定と同じ残予算を一度だけ消化する() {
    let report = report(&[
        ("fixed", true, 0, 600, 300, false),
        ("next", false, 600, 900, 300, false),
    ]);
    let activity = activity(&[("fixed", 0, 300)], 120);
    let series = Series::build(&report, &[], &activity);
    assert_eq!(series.at(120).one, 480);
    assert_eq!(series.at(240).one, 420);
    assert_eq!(series.at(480).one, 300);
    assert_eq!(series.at(600).one, 300);
    assert_eq!(series.at(900).one, 0);
}

#[test]
fn 固定枠の整数秒配分と残量ゼロの正確な時刻を保持する() {
    let report = report(&[("fixed", true, 0, 120, 47, false)]);
    let series = Series::build(&report, &[], &activity(&[("fixed", 0, 47)], 1));
    for time in 1..=120 {
        assert_eq!(series.at(time).one, (46 - 47 * time / 120).max(0).into());
    }
    assert!(series
        .points
        .iter()
        .any(|point| point.time == 118 && point.one == 0));
}

#[test]
fn 固定タスクの超過分は通常区間の保存順で配置する() {
    let report = report(&[
        ("fixed", true, 0, 300, 150, true),
        ("active", false, 0, 600, 600, false),
        ("next", false, 300, 600, 300, false),
        ("fixed", false, 900, 1200, 300, true),
    ]);
    let series = Series::build(&report, &[], &activity(&[("active", 0, 600)], 60));
    assert_eq!(series.at(840).one, 300);
    assert_eq!(series.at(900).one, 240);
    assert_eq!(series.at(1140).one, 0);
}

#[test]
fn 終端までに収まらない残量は残して無限大を維持する() {
    let mut report = report(&[
        ("active", false, 0, 600, 600, false),
        ("fixed", true, 180, 300, 60, true),
    ]);
    report.end = 600;
    report.free_minutes.truncate(10);
    let series = Series::build(&report, &[], &activity(&[("active", 0, 600)], 120));
    assert_eq!(series.at(600).one, 120);
    assert!(series.at(600).ratios().into_iter().all(f64::is_infinite));
}

#[test]
fn 分割予定をまとめ未消化予算を二重に計上しない() {
    let report = report(&[
        ("active", false, 0, 300, 300, false),
        ("fixed", true, 300, 420, 60, true),
        ("active", false, 420, 720, 300, false),
    ]);
    let series = Series::build(&report, &[], &activity(&[("active", 120, 600)], 480));
    assert_eq!(series.at(480).one, 240);
    assert_eq!(series.at(720).one, 0);
    assert_eq!(series.at(1200).one, 0);
}

#[test]
fn 端末完了のタスクだけを除外して残りを予測する() {
    let report = report(&[
        ("active", false, 0, 600, 600, false),
        ("completed", false, 600, 900, 300, false),
        ("remaining", false, 900, 1200, 300, false),
    ]);
    let mut activity = activity(&[("active", 0, 600)], 120);
    activity.completed_tasks.insert("completed".into());
    let completions = [(120, report.tasks["completed"].clone())];
    let series = Series::build(&report, &completions, &activity);
    assert_eq!(series.at(120).one, 780);
    assert_eq!(series.at(600).one, 300);
    assert_eq!(series.at(900).one, 300);
    assert_eq!(series.at(1200).one, 0);
}

#[test]
fn 旧保存形式とセッションなしは従来予測を維持する() {
    let report = report(&[("active", false, 0, 600, 600, false)]);
    let activity = activity(&[("active", 300, 600)], 700);
    assert_eq!(Series::build(&report, &[], &activity).at(900).one, 0);
    let mut value = serde_json::to_value(&report).unwrap();
    value.as_object_mut().unwrap().remove("reservations");
    let legacy: RhoHistory = serde_json::from_value(value).unwrap();
    assert!(legacy.reservations.is_none());
    assert_eq!(Series::build(&legacy, &[], &activity).at(900).one, 200);
    let no_sessions = Series::build(&report, &[], &Default::default());
    assert_eq!(no_sessions.at(300).one, 300);
    assert_eq!(no_sessions.at(600).one, 0);
    assert!(no_sessions == Series::build(&legacy, &[], &Default::default()));
}
