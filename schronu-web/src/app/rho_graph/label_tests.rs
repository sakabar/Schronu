use super::tests::fixture;
use super::*;
use schronu_shared::rho::RhoCompletion;

fn render_labels(report: RhoHistory) -> Vec<String> {
    let mut dom =
        VirtualDom::new_with_props(|report: RhoHistory| rsx! { RhoGraph { report } }, report);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    let (_, axis) = html.split_once("class=\"rho-times\"").unwrap();
    let (axis, _) = axis.split_once("</ul>").unwrap();
    axis.split("<li ")
        .skip(1)
        .map(|row| row.split_once("</li>").unwrap().0.to_owned())
        .collect()
}

#[test]
fn グラフ下に交点時刻をしきい値ごとの色で時刻順に表示する() {
    let mut free_minutes = vec![false; 90];
    free_minutes[..3].fill(true);
    free_minutes[80..].fill(true);
    let labels = render_labels(RhoHistory {
        today: false,
        observed: 90 * 60,
        completed: vec![
            RhoCompletion {
                end: 427,
                actual: 307,
                estimate: 307,
                repetitive: false,
            },
            RhoCompletion {
                end: 475,
                actual: 0,
                estimate: 400,
                repetitive: true,
            },
        ],
        one: 0,
        repeat: 0,
        unfinished_count: 0,
        free_minutes,
        ..fixture()
    });
    let crossings: Vec<_> = labels
        .iter()
        .filter(|label| label.contains("rho-crossing-"))
        .collect();
    assert_eq!(crossings.len(), 2, "{labels:?}");
    for (label, mark, position, name, class) in [
        (
            crossings[0],
            "①06:01",
            "1.111%",
            "全体と単発のρ=1の交点 06:01",
            "rho-crossing-1 both",
        ),
        (
            crossings[1],
            "⓪06:07",
            "7.778%",
            "全体と単発のρ=0の交点 06:07",
            "rho-crossing-0 both",
        ),
    ] {
        assert!(label.contains(name), "{label}");
        assert!(label.contains(class), "{label}");
        assert!(label.contains(position), "{label}");
        assert!(label.contains(&format!(">{mark}</span>")), "{label}");
    }
    for fixed in ["06:00", "06:45", "07:30"] {
        assert!(
            labels.iter().all(|label| !label.contains(fixed)),
            "{labels:?}"
        );
    }
}

#[test]
fn 実績から予測へ折り返す山と予測中の谷に全体の枠を付ける() {
    let labels = render_labels(RhoHistory {
        end: 600,
        observed: 300,
        one: 0,
        repeat: 180,
        free_minutes: vec![true; 10],
        forecast: vec![schronu_shared::rho::RhoPlanSegment {
            start: 300,
            end: 420,
            work: 120,
            repetitive: true,
        }],
        ..fixture()
    });
    for (text, name, class) in [
        ("∧06:05", "全体の山 06:05", "rho-peak rep"),
        ("∨06:07", "全体の谷 06:07", "rho-trough rep"),
    ] {
        assert!(
            labels
                .iter()
                .any(|label| label.contains(text) && label.contains(name) && label.contains(class)),
            "{labels:?}"
        );
    }
}

#[test]
fn 単発だけが反転幅に達した山に単発の枠を付ける() {
    let labels = render_labels(RhoHistory {
        end: 1200,
        observed: 60,
        one: 96,
        repeat: 960,
        free_minutes: vec![true; 20],
        forecast: vec![schronu_shared::rho::RhoPlanSegment {
            start: 60,
            end: 120,
            work: 96,
            repetitive: false,
        }],
        ..fixture()
    });
    assert!(
        labels.iter().any(|label| label.contains("rho-peak one")
            && label.contains("単発の山 06:01")
            && label.contains(">∧06:01</span>")),
        "{labels:?}"
    );
}

#[test]
fn 予測の空きが一分未満なら下降の値幅を引き継ぎ一分なら谷を表示する() {
    use schronu_shared::rho::RhoPlanSegment;

    for (gap, expected) in [(29, "∨06:08"), (59, "∨06:09"), (60, "∨06:07")] {
        let labels = render_labels(RhoHistory {
            end: 1200,
            today: false,
            observed: -1,
            one: 0,
            repeat: 720,
            free_minutes: vec![true; 20],
            forecast: vec![
                RhoPlanSegment {
                    start: 0,
                    end: 450,
                    work: 450,
                    repetitive: true,
                },
                RhoPlanSegment {
                    start: 450 + gap,
                    end: 510 + gap,
                    work: 60,
                    repetitive: true,
                },
            ],
            ..fixture()
        });
        let valleys: Vec<_> = labels.iter().filter(|l| l.contains("rho-trough")).collect();
        assert_eq!(valleys.len(), 1, "gap={gap} {labels:?}");
        assert!(valleys[0].contains(expected), "gap={gap} {valleys:?}");
    }
}

#[test]
fn 上限で横ばいの山は垂直落下の直前だけに付ける() {
    let report = RhoHistory {
        end: 600,
        observed: 700,
        today: false,
        one: 0,
        repeat: 0,
        free_minutes: vec![true; 10],
        completed: [(450, 30), (480, 420)]
            .map(|(end, estimate)| RhoCompletion {
                end,
                actual: 0,
                estimate,
                repetitive: true,
            })
            .into(),
        ..fixture()
    };
    let data = Series::build(&report, &[]);
    let turns: Vec<_> = data
        .marks
        .into_iter()
        .filter(|((_, kind), _)| matches!(kind, Mark::Peak | Mark::Trough))
        .collect();
    assert_eq!(turns, [((8, Mark::Peak), Source::Overall)]);
}

#[test]
fn 交点の横位置を保って近いラベルを別の行へ置く() {
    let report = RhoHistory {
        end: 13 * 3600,
        ..fixture()
    };
    let mut data = Series::build(&report, &[]);
    data.marks = [
        (0, Mark::Zero),
        (1, Mark::One),
        (390, Mark::Trough),
        (779, Mark::Peak),
        (780, Mark::Zero),
        (780, Mark::One),
        (780, Mark::Peak),
        (780, Mark::Trough),
    ]
    .into_iter()
    .map(|key| (key, Source::Single))
    .collect();
    let positions: Vec<_> = axis_labels(&data, 200.)
        .into_iter()
        .map(|label| (label.minute, label.mark, label.x, label.row))
        .collect();
    assert_eq!(
        positions,
        [
            (0, Mark::Zero, 0., 1),
            (1, Mark::One, data.x(60) / 10., 2),
            (390, Mark::Trough, 50., 3),
            (779, Mark::Peak, data.x(779 * 60) / 10., 1),
            (780, Mark::Zero, 100., 2),
            (780, Mark::One, 100., 4),
            (780, Mark::Peak, 100., 5),
            (780, Mark::Trough, 100., 6),
        ]
    );
}
