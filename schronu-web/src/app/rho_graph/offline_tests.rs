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
        let baseline = Series::build(&report, &[]);
        for (end, residual) in [(250, 110), (337, 88), (618, 0)] {
            let data = Series::build(&report, &[(end, plan.clone())]);
            for time in [120, end - 1] {
                assert_eq!(data.at(time), baseline.at(time));
            }
            for time in [end, end + 1, 650] {
                let point = data.at(time);
                assert_eq!((point.one, point.repeat), (50, 20));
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
        let data = Series::build(&future, &[(-100, plan)]);
        assert_eq!((data.at(0).one, data.at(0).repeat), (50, 20));
        assert_eq!((data.at(600).one, data.at(600).repeat), (50, 20));
    }
}

#[test]
fn 保存時点の基準値は端末完了後の予測値から独立する() {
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
    let saved = super::series::saved_point(&report);
    assert_eq!(saved, Series::build(&report, &[]).at(120));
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
    );
    assert_eq!((saved.one, day.at(120).one), (280, 40));
    assert_ne!(saved.ratios(), day.at(120).ratios());
}
