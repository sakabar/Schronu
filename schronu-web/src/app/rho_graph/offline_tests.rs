use super::series::Series;
use super::tests::fixture;
use schronu_shared::rho::RhoHistory;

#[test]
fn 端末完了は早期途中消化後の残量だけを完了秒に解放する() {
    use schronu_shared::rho::{RhoPlanSegment, RhoTaskPlan};
    for repetitive in [false, true] {
        let plan = RhoTaskPlan {
            work: 110,
            repetitive,
            segments: vec![0, 1],
        };
        let report = RhoHistory {
            one: 50 + if repetitive { 0 } else { 110 },
            repeat: 20 + if repetitive { 110 } else { 0 },
            observed: 120,
            forecast: vec![
                RhoPlanSegment {
                    start: 300,
                    end: 400,
                    work: 60,
                    repetitive,
                },
                RhoPlanSegment {
                    start: 500,
                    end: 600,
                    work: 50,
                    repetitive,
                },
            ],
            ..fixture()
        };
        let baseline = Series::build(&report, &[], &Default::default());
        for (end, residual) in [(250, 110), (337, 88), (618, 0)] {
            let data = Series::build(&report, &[(end, plan.clone())], &Default::default());
            for time in [120, end - 1] {
                assert_eq!(data.at(time), baseline.at(time));
            }
            for time in [end, end + 1, 650] {
                let point = data.at(time);
                assert_eq!((point.one, point.repeat), (50, 20));
                assert_eq!(point.available, report.end - time);
                assert_eq!(
                    point.ratios(),
                    schronu_shared::rho::load_ratios(50, 20, point.available.into())
                );
            }
            if residual > 0 {
                let sides: Vec<_> = data
                    .points
                    .iter()
                    .filter(|p| p.time == end)
                    .map(|p| p.one + p.repeat)
                    .collect();
                assert_eq!(sides, [70 + residual, 70]);
            }
        }
        // This day starts after the completion. The other allocations still contribute.
        let future = RhoHistory {
            today: false,
            observed: -3600,
            ..report
        };
        let data = Series::build(&future, &[(-100, plan)], &Default::default());
        assert_eq!((data.at(0).one, data.at(0).repeat), (50, 20));
        assert_eq!((data.at(600).one, data.at(600).repeat), (50, 20));
    }
}

#[test]
fn 保存と同じ秒の完了で予測上の実タスク残量を解放する() {
    use schronu_shared::rho::{RhoCompletion, RhoTaskPlan};
    let report = RhoHistory {
        observed: 120,
        one: 240,
        repeat: 60,
        completed: vec![RhoCompletion {
            end: 140,
            actual: 40,
            estimate: 60,
            repetitive: false,
        }],
        ..fixture()
    };
    let saved = Series::build(&report, &[], &Default::default()).at(120);
    let day = Series::build(
        &report,
        &[(
            120,
            RhoTaskPlan {
                work: 240,
                repetitive: false,
                segments: vec![],
            },
        )],
        &Default::default(),
    );
    assert_eq!((saved.one, day.at(120).one), (280, 40));
    assert_ne!(saved.ratios(), day.at(120).ratios());
}

#[test]
fn 保存時刻と現在時刻を各論理日の該当位置に独立した点線で描く() {
    use super::RhoGraph;
    use chrono::NaiveDate;
    use dioxus::prelude::*;

    // 1970-01-02 06:00 JST
    const START: i64 = 21 * 3600;
    let day = NaiveDate::from_ymd_opt(1970, 1, 2).unwrap();
    for (saved_today, length, elapsed, current_x, initial_time) in [
        (true, 3600, 1800, Some(500), "06:30:00"),
        (true, 3600, 2700, Some(750), "06:45:00"),
        (true, 900, 450, Some(500), "06:07:30"),
        (true, 3600, 3601, None, "07:00:00"),
        (false, 3600, -1, None, "06:00:00"),
        (false, 3600, 0, Some(0), "06:00:00"),
        (false, 3600, 3600, Some(1000), "07:00:00"),
        (true, 25 * 3600, 24 * 3600, None, "31:00:00"),
    ] {
        let mut dom = VirtualDom::new_with_props(
            |(day, saved_today, length, elapsed): (NaiveDate, bool, i64, i64)| {
                let now_ms = use_signal(move || (START + elapsed) * 1000);
                let report = RhoHistory {
                    start: START,
                    end: START + length,
                    today: saved_today,
                    observed: if saved_today { START + 1800 } else { START - 1 },
                    free_minutes: vec![true; (length / 60) as usize],
                    ..fixture()
                };
                rsx! { RhoGraph { report, offline_clock: (day, now_ms.into()) } }
            },
            (day, saved_today, length, elapsed),
        );
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        let position = |class: &str| {
            html.split("<line").skip(1).find_map(|line| {
                let tag = line.split('>').next()?;
                if !tag.contains(&format!("class=\"{class}\"")) {
                    return None;
                }
                let x = tag.split("x1=\"").nth(1)?.split('"').next()?;
                assert!(tag.contains(&format!("x2=\"{x}\"")));
                Some(x.parse::<f64>().unwrap())
            })
        };
        assert!(html.contains(">保存時刻</span>") && html.contains(">現在時刻</span>"));
        let saved_x = (saved_today && length >= 1800).then_some(1800. / length as f64 * 1000.);
        assert_eq!(position("rho-saved-time"), saved_x);
        assert_eq!(position("rho-now"), current_x.map(f64::from));
        assert_eq!(position("rho-observed"), None);
        assert!(
            html.contains(&format!("aria-valuetext=\"{initial_time}\"")),
            "{html}"
        );
    }
}
