use super::{series::Series, tests::fixture};
use crate::client::offline::tests::{family, TASK};
use crate::client::rho_activity::RhoActivity;
use schronu_shared::rho::{RhoHistory, RhoPlanSegment, RhoTaskPlan};

#[test]
fn 計測中の消化はタスクの日別残量で止まり予定と二重にならない() {
    let mut device = family();
    device.start(TASK, 60_000).unwrap();
    let mut session = device.sessions.remove(0);
    session.estimated_work_seconds_at_start = 1800;
    session.actual_work_seconds_at_start = 0;
    for repetitive in [false, true] {
        let report = RhoHistory {
            observed: 120,
            one: if repetitive { 600 } else { 2400 },
            repeat: if repetitive { 1800 } else { 0 },
            tasks: [(
                TASK.into(),
                RhoTaskPlan {
                    work: 1800,
                    repetitive,
                    segments: vec![0, 1],
                },
            )]
            .into(),
            forecast: [(120, 1320), (3500, 4100)]
                .map(|(start, end)| RhoPlanSegment {
                    start,
                    end,
                    work: end - start,
                    repetitive,
                })
                .into(),
            ..fixture()
        };
        for (end, burned) in [(660, 600), (3060, 1800)] {
            let activity = RhoActivity {
                sessions: vec![(session.clone(), end)],
                recorded: vec![],
                completed_tasks: Default::default(),
            };
            let series = Series::build(&report, &[], &activity);
            assert_eq!(series.cutoff, end);
            for (time, work) in [(60, 1800), (120, 1740), (end, 1800 - burned), (4100, 0)] {
                let point = series.at(time);
                let expected = if repetitive {
                    (600, work)
                } else {
                    (600 + work, 0)
                };
                assert_eq!(
                    (point.one, point.repeat),
                    expected,
                    "time={time}, end={end}"
                );
            }
        }
    }
}

#[test]
fn 両画面で五十分の計測を実績の式と交点に反映し再取得で重複させない() {
    use crate::app::{offline_rho_view::SavedRhoView, rho_view::RhoView};
    use crate::client::state::RhoViewState;
    use dioxus::prelude::*;
    use schronu_shared::rho::RhoCompletion;
    use std::rc::Rc;
    let start = chrono::DateTime::parse_from_rfc3339("2026-11-17T06:00:00+09:00")
        .unwrap()
        .timestamp();
    let day: chrono::NaiveDate = "2026-11-17".parse().unwrap();
    let began = start + 300;
    let now = began + 3000;
    let mut device = family();
    device.start(TASK, began * 1000).unwrap();
    device.sessions[0].estimated_work_seconds_at_start = 1800;
    device.sessions[0].actual_work_seconds_at_start = 0;
    let active = RhoActivity {
        sessions: vec![(device.sessions[0].clone(), now)],
        recorded: vec![],
        completed_tasks: Default::default(),
    };
    let mut report = RhoHistory {
        start,
        end: start + 3600,
        observed: began + 60,
        today: true,
        free_minutes: vec![true; 60],
        one: 2100,
        repeat: 0,
        tasks: [(
            TASK.into(),
            RhoTaskPlan {
                work: 1800,
                repetitive: false,
                segments: vec![0],
            },
        )]
        .into(),
        forecast: vec![RhoPlanSegment {
            start: now,
            end: now + 1800,
            work: 1800,
            repetitive: false,
        }],
        completed: vec![RhoCompletion {
            end: start + 120,
            actual: 60,
            estimate: 60,
            repetitive: false,
        }],
        ..fixture()
    };
    for refreshed in [false, true] {
        if refreshed {
            report.completed.push(RhoCompletion {
                end: now,
                actual: now - began,
                estimate: 1800,
                repetitive: false,
            });
            report.observed = now;
            report.one = 300;
            report.tasks.clear();
            report.forecast.clear();
            device.sessions.clear();
        }
        let view = RhoViewState {
            day,
            last_date: day,
            report: Some(report.clone()),
            activity: active.clone(),
            loading: false,
            error: None,
        };
        let mut online = VirtualDom::new_with_props(
            |state: RhoViewState| rsx! { RhoView { state, navigation: rsx! {} } },
            view,
        );
        device.bundle.rho_days.insert(day, report.clone());
        let mut offline = VirtualDom::new_with_props(
            |(state, day, now): (
                Rc<crate::client::offline::OfflineState>,
                chrono::NaiveDate,
                i64,
            )| {
                rsx! {
                    SavedRhoView { state, day, now_ms: now * 1000, on_select: |_| {} }
                }
            },
            (Rc::new(device.clone()), day, now),
        );
        for dom in [&mut online, &mut offline] {
            dom.rebuild_in_place();
            let html = dioxus::ssr::render(dom);
            assert!(
                html.contains(">06:55:00<") && html.contains(">実績<"),
                "{html}"
            );
            assert!(
                html.contains(">∨06:02<") && html.contains(">①06:55<"),
                "{html}"
            );
            assert_eq!(html.matches("= 1.00, Lq = inf").count(), 2, "{html}");
        }
    }
}

#[test]
fn 対応表のない旧データは別タスクの残量を消化しない() {
    let original = fixture();
    let mut json = serde_json::to_value(&original).unwrap();
    json.as_object_mut().unwrap().remove("tasks");
    let restored: RhoHistory = serde_json::from_value(json).unwrap();
    let mut device = family();
    device.start(TASK, 0).unwrap();
    let activity = RhoActivity {
        sessions: vec![(device.sessions.remove(0), 3000)],
        recorded: vec![],
        completed_tasks: Default::default(),
    };
    let graph = Series::build(&restored, &[], &activity);
    let previous = Series::build(&original, &[], &Default::default());
    assert_eq!(graph.at(3000), previous.at(3000));
    assert_eq!(graph.forecast_paths, previous.forecast_paths);
}
