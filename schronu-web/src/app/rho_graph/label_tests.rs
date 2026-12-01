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
fn 空白は作業間の利用可能な連続三分から確認し短い見積は着手に表示する() {
    let mut free_minutes = vec![true; 30];
    free_minutes[15] = false;
    let completed = [
        (60, 120, 2),
        (299, 330, 2),   // 179 seconds after the first task
        (510, 600, 2),   // exactly 180 seconds
        (520, 540, 1),   // overlaps the longer task
        (535, 555, 0),   // same displayed minute
        (1200, 1250, 2), // gap 600..1200 is split at 900..960
    ]
    .map(|(start, end, estimate)| RhoCompletion {
        end,
        actual: end - start,
        estimate,
        repetitive: false,
    })
    .into();
    let labels = render_labels(RhoHistory {
        end: 1800,
        today: false,
        observed: 1900,
        free_minutes,
        completed,
        ..fixture()
    });
    let valleys: Vec<_> = labels
        .iter()
        .filter(|label| label.contains("rho-trough"))
        .collect();
    assert_eq!(valleys.len(), 4, "{valleys:?}");
    for (label, time) in valleys
        .into_iter()
        .zip(["06:05", "06:08", "06:10", "06:16"])
    {
        assert!(
            label.contains(&format!("谷 {time}")) && label.contains(&format!(">∨{time}<")),
            "{label}"
        );
        assert!(label.contains("class=\"rho-trough\""), "{label}");
    }
}

#[test]
fn 交点の横位置を保って近いラベルを別の行へ置く() {
    let report = RhoHistory {
        end: 13 * 3600,
        ..fixture()
    };
    let mut data = Series::build(&report, &[], &Default::default());
    data.marks = [
        (0, Mark::Zero),
        (1, Mark::One),
        (390, Mark::Trough),
        (779, Mark::Trough),
        (780, Mark::Zero),
        (780, Mark::One),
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
            (779, Mark::Trough, data.x(779 * 60) / 10., 1),
            (780, Mark::Zero, 100., 2),
            (780, Mark::One, 100., 4),
            (780, Mark::Trough, 100., 5),
        ]
    );
}
