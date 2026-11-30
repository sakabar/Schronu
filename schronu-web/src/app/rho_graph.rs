mod readout;
mod series;

use crate::client::local_time::jst_logical_date;
use dioxus::prelude::*;
use schronu_shared::rho::RhoHistory;
use series::{plot_y, Series, CROSSING_LEVELS, MAX_RATIO};
use std::collections::BTreeSet;

const CROSSING_LABEL_WIDTH: f64 = 48.;
const CROSSING_LABEL_GAP: f64 = 4.;

fn clock(elapsed: i64, seconds: bool) -> String {
    let elapsed = elapsed + 6 * 3600;
    let hours = elapsed / 3600;
    let minutes = elapsed % 3600 / 60;
    if seconds {
        format!("{hours:02}:{minutes:02}:{:02}", elapsed % 60)
    } else {
        format!("{hours:02}:{minutes:02}")
    }
}

#[component]
pub(super) fn RhoGraph(
    report: ReadSignal<RhoHistory>,
    offline_clock: Option<(chrono::NaiveDate, ReadSignal<i64>)>,
    #[props(default)] completions: ReadSignal<Vec<(i64, schronu_shared::rho::RhoTaskPlan)>>,
) -> Element {
    let series = use_memo(move || Series::build(&report.read(), &completions.read()));
    let mut selection = use_signal(|| None::<(i64, i64)>);
    let mut width = use_signal(|| 0.);
    let r = report.read();
    let data = series.read();
    let start = data.start;
    let end = data.end;
    let cutoff = data.cutoff;
    let future = r.observed < start && !r.today;
    let forecast_from = data.forecast_from;
    let offline_initial_time = use_hook(|| {
        let (day, clock) = offline_clock?;
        let now_ms = *clock.peek();
        let today = jst_logical_date(now_ms)?;
        Some(match day.cmp(&today) {
            std::cmp::Ordering::Less => end,
            std::cmp::Ordering::Equal => now_ms.div_euclid(1000).clamp(start, end),
            std::cmp::Ordering::Greater => start,
        })
    });
    let time = selection()
        .filter(|(day, _)| *day == start)
        .map(|(_, t)| t.clamp(start, end))
        .or(offline_initial_time)
        .unwrap_or(if future { start } else { cutoff });
    let point = data.at(time);
    let corrected_at_cutoff =
        time == cutoff && completions.read().iter().any(|(end, _)| *end <= cutoff);
    let predicted = future || (r.today && (time > cutoff || corrected_at_cutoff));
    let green_y = plot_y(0.7);
    let green_height = 130. - green_y;
    let pointer = move |evt: PointerEvent| {
        if width() > 0. {
            let fraction = (evt.element_coordinates().x / width()).clamp(0., 1.);
            selection.set(Some((
                start,
                (start + (fraction * (end - start) as f64).round() as i64).min(end),
            )));
        }
    };
    if r.completed.is_empty() && r.unfinished_count == 0 {
        return rsx! {p { "対象タスクなし" }};
    }
    rsx! {
        figure { class:"rho-graph",
            figcaption { span {class:"rho-key rep","rep ρ (全体)"} span {class:"rho-key one","one ρ (単発)"} }
            div { class:"rho-style-legend",
                span { class:"rho-style actual", "実線 実績" }
                span { class:"rho-style forecast", "破線 予測" }
                if offline_clock.is_some() {
                    span { class:"rho-time-key rho-saved-time", "保存時刻" }
                    span { class:"rho-time-key rho-now", "現在時刻" }
                }
            }
            div {class:"rho-axes",
                div {class:"rho-scale",aria_label:"ρ",
                    for (label,coord) in [("≧1.1",plot_y(MAX_RATIO)),("1.0",plot_y(1.0)),("0.7",green_y),("0.0",130.)] {
                        span {style:"top:{coord/136.*100.}%", "{label}"}
                    }
                }
                div {class:"rho-plot",
                    onresize:move |evt| if let Ok(size)=evt.get_content_box_size(){width.set(size.width);},
                    onpointermove:pointer, onpointerdown:pointer,
                    svg { view_box:"0 0 1000 136", preserve_aspect_ratio:"none", role:"img", "aria-label":"時刻別の全体と単発のρ",
                        rect {class:"rho-green",x:"0",y:"{green_y}",width:"1000",height:"{green_height}"}
                        if let Some(from) = forecast_from {
                            rect {class:"rho-forecast-background",x:"{data.x(from)}",y:"0",width:"{1000. - data.x(from)}",height:"130"}
                        }
                        for level in [plot_y(MAX_RATIO),plot_y(1.0),green_y,130.] {line {class:"rho-grid",x1:"0",x2:"1000",y1:"{level}",y2:"{level}"}}
                        RhoPaths { series }
                        TimeMarkers { series, selected: time, observed: r.today.then_some(r.observed), offline_clock }
                    }
                    if forecast_from.is_some() {
                        span {class:"rho-forecast-label", style:"right:.3rem", "予測"}
                    }
                }
                RhoCrossingLabels { series, width }
            }
            label {class:"rho-time-picker","時刻"
                input {r#type:"range",min:"{start}",max:"{end}",step:"1",value:"{time}",aria_valuetext:clock(time - start, true),
                    oninput:move |e| if let Ok(t)=e.value().parse(){selection.set(Some((start,t)))}
                }
            }
            output {class:"rho-readout",
                span {class:"rho-readout-time",
                    strong {"{clock(time - start, true)}"}
                    span {if predicted { "予測" } else { "実績" }}
                }
                {readout::equations(point)}
            }
        }
    }
}

#[component]
fn RhoCrossingLabels(series: Memo<Series>, width: ReadSignal<f64>) -> Element {
    let data = series.read();
    if data.crossing_minutes.iter().all(BTreeSet::is_empty) {
        return rsx! {};
    }
    let width = width();
    rsx! {
        ul { class: "rho-times", role: "list", style: "--rho-crossing-width:{CROSSING_LABEL_WIDTH}px",
            for (elapsed, x, row, level) in crossing_labels(&data, width) {
                {
                    let time = clock(elapsed, false);
                    let level = CROSSING_LEVELS[level];
                    rsx! {
                        li { key: "{elapsed}-{level}", class: "rho-crossing-{level}",
                            aria_label: "ρ={level}の交点 {time}",
                            style: "--rho-crossing-x:{x:.3}%;grid-row:{row}",
                            span { "{time}" }
                        }
                    }
                }
            }
        }
    }
}

fn crossing_labels(data: &Series, width: f64) -> Vec<(i64, f64, usize, usize)> {
    let mut crossings: Vec<_> = data
        .crossing_minutes
        .iter()
        .enumerate()
        .flat_map(|(level, minutes)| minutes.iter().map(move |&minute| (minute, level)))
        .collect();
    crossings.sort_unstable();
    let mut occupied_until = Vec::new();
    crossings
        .into_iter()
        .map(|(minute, level)| {
            let elapsed = minute * 60;
            let x = data.x(data.start + elapsed) / 10.;
            let left = (width * x / 100. - CROSSING_LABEL_WIDTH / 2.)
                .clamp(0., (width - CROSSING_LABEL_WIDTH).max(0.));
            let right_with_gap = left + CROSSING_LABEL_WIDTH + CROSSING_LABEL_GAP;
            let row = occupied_until.iter().position(|&right| right <= left);
            let row = match row {
                Some(row) => {
                    occupied_until[row] = right_with_gap;
                    row + 1
                }
                None => {
                    occupied_until.push(right_with_gap);
                    occupied_until.len()
                }
            };
            (elapsed, x, row, level)
        })
        .collect()
}

#[component]
fn TimeMarkers(
    series: Memo<Series>,
    selected: i64,
    observed: Option<i64>,
    offline_clock: Option<(chrono::NaiveDate, ReadSignal<i64>)>,
) -> Element {
    let data = series.read();
    let range = data.start..=data.end;
    let (reference, class, label) = if offline_clock.is_some() {
        (
            observed.filter(|t| range.contains(t)),
            "rho-saved-time",
            "保存時刻",
        )
    } else {
        (
            observed.map(|t| t.clamp(data.start, data.end)),
            "rho-observed",
            "観測時刻",
        )
    };
    let current = offline_clock.and_then(|(day, clock)| {
        let now_ms = clock();
        let now = now_ms.div_euclid(1000);
        let today = jst_logical_date(now_ms);
        (today == Some(day) && range.contains(&now)).then_some(now)
    });
    rsx! {
        if let Some(time) = reference {
            line { class, "aria-label": label, x1: "{data.x(time)}", x2: "{data.x(time)}", y1: "0", y2: "130" }
        }
        if let Some(time) = current {
            line { class: "rho-now", "aria-label": "現在時刻", x1: "{data.x(time)}", x2: "{data.x(time)}", y1: "0", y2: "130" }
        }
        if reference != Some(selected) && current != Some(selected) {
            line { class: "rho-selected", x1: "{data.x(selected)}", x2: "{data.x(selected)}", y1: "0", y2: "130" }
        }
    }
}

#[component]
fn RhoPaths(series: Memo<Series>) -> Element {
    let data = series.read();
    rsx! {
        path {class:"rho-line rep", d:"{data.paths[0]}"}
        path {class:"rho-line one", d:"{data.paths[1]}"}
        path {class:"rho-line rep forecast", d:"{data.forecast_paths[0]}"}
        path {class:"rho-line one forecast", d:"{data.forecast_paths[1]}"}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use schronu_shared::rho::RhoCompletion;

    pub(super) fn fixture() -> RhoHistory {
        RhoHistory {
            start: 0,
            end: 90 * 60,
            observed: 66 * 60 + 37,
            today: true,
            last_selectable_date: "2026-12-26".into(),
            forecast: vec![],
            completed: vec![],
            one: 1006,
            repeat: 2679,
            unfinished_count: 2,
            free_minutes: vec![true; 90],
        }
    }

    #[test]
    fn 過去当日未来のグラフにrhoが1の基準線と目盛を表示する() {
        for (today, observed) in [(false, 100 * 60), (true, 66 * 60), (false, -60)] {
            let mut dom = VirtualDom::new_with_props(
                |report: RhoHistory| rsx! { RhoGraph { report } },
                RhoHistory {
                    today,
                    observed,
                    ..fixture()
                },
            );
            dom.rebuild_in_place();
            let html = dioxus::ssr::render(&dom);
            assert_eq!(html.matches(">≧1.1</span>").count(), 1, "{html}");
            assert_eq!(html.matches("1.1</span>").count(), 1, "{html}");
            assert!(!html.contains(">∞</span>"), "{html}");
            assert!(html.contains(">1.0</span>"), "{html}");
            let y = plot_y(1.0);
            assert!(
                html.split("<line").skip(1).any(|element| {
                    let tag = element.split('>').next().unwrap();
                    [
                        "class=\"rho-grid\"".to_owned(),
                        "x1=\"0\"".to_owned(),
                        "x2=\"1000\"".to_owned(),
                        format!("y1=\"{y}\""),
                        format!("y2=\"{y}\""),
                    ]
                    .iter()
                    .all(|attribute| tag.contains(attribute))
                }),
                "{html}"
            );
        }
    }

    #[test]
    fn グラフ下に交点時刻をしきい値ごとの色で時刻順に表示する() {
        let mut free_minutes = vec![false; 90];
        free_minutes[80..].fill(true);
        let mut dom = VirtualDom::new_with_props(
            |report: RhoHistory| rsx! { RhoGraph { report } },
            RhoHistory {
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
            },
        );
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        let (_, times) = html.split_once("class=\"rho-times\"").unwrap();
        let (times, _) = times.split_once("<label").unwrap();
        let labels: Vec<_> = times.split("<li ").skip(1).collect();
        assert_eq!(labels.len(), 2, "{times}");
        for (label, class, position, time) in [
            (labels[0], "rho-crossing-1", "3.333%", "06:03"),
            (labels[1], "rho-crossing-0", "7.778%", "06:07"),
        ] {
            assert!(label.contains(class), "{label}");
            assert!(label.contains(position), "{label}");
            assert!(label.contains(&format!(">{time}</span></li>")), "{label}");
        }
        for fixed in ["06:00", "06:45", "07:30"] {
            assert!(!times.contains(fixed), "{times}");
        }
    }

    #[test]
    fn 交点の横位置を保って近いラベルを別の行へ置く() {
        let report = RhoHistory {
            end: 13 * 3600,
            ..fixture()
        };
        let mut data = Series::build(&report, &[]);
        data.crossing_minutes = [BTreeSet::from([0, 779, 780]), BTreeSet::from([1, 390, 780])];
        let labels = crossing_labels(&data, 200.);
        assert_eq!(labels[0], (0, 0., 1, 0));
        assert_eq!(labels[2], (390 * 60, 50., 1, 1)); // 12:30 is halfway from 06:00 to 19:00.
        assert_eq!(
            labels[4..],
            [(780 * 60, 100., 2, 0), (780 * 60, 100., 3, 1)]
        );
        assert_eq!(
            labels.iter().map(|label| label.2).collect::<Vec<_>>(),
            [1, 2, 1, 1, 2, 3]
        );
    }

    #[test]
    fn 観測時点の計算式には有限超過と単発無限の実値を表示する() {
        let mut dom = VirtualDom::new(|| rsx! {RhoGraph {report:fixture()}});
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        // At 07:06:37, 3,685 seconds of work remain against 1,403 available seconds.
        for label in [
            "= (0.28 + 0.74)",
            "/ (0.28 + 0.74 - 0 - 38/60)",
            "= 2.63, Lq = inf",
            "= (0.28 + 0.00)",
            "/ (0.28 + 0.00 - 0 - 38/60)",
            "inf, Lq = inf",
            "rho-observed",
        ] {
            assert!(html.contains(label), "{label}: {html}");
        }
        for label in ["単発残量", "反復残量", "残り利用可能時間"] {
            assert!(!html.contains(label));
        }
    }

    #[test]
    fn 実績と予測は完了後の容量ゼロでも両系列をゼロに保つ() {
        let midnight = 18 * 3600;
        let end = midnight + 1800;
        let completed_at = midnight + 26 * 60 + 48;
        let report = RhoHistory {
            end,
            observed: midnight,
            one: 0,
            repeat: 1500,
            unfinished_count: 1,
            free_minutes: vec![true; (end / 60) as usize],
            forecast: vec![schronu_shared::rho::RhoPlanSegment {
                start: midnight,
                end: completed_at,
                work: 1500,
                repetitive: true,
            }],
            ..fixture()
        };
        let forecast = Series::build(&report, &[]);
        assert_eq!(forecast.at(midnight).ratios(), [1500. / 1800., 0.]);
        let history = Series::build(
            &RhoHistory {
                today: false,
                observed: end + 1,
                repeat: 0,
                unfinished_count: 0,
                forecast: vec![],
                completed: vec![RhoCompletion {
                    end: completed_at,
                    actual: 1,
                    estimate: 3741,
                    repetitive: true,
                }],
                ..report
            },
            &[],
        );
        assert_eq!(history.at(midnight).ratios(), [3741. / 1800., 0.]);
        for time in end - 59..=end {
            for series in [&history, &forecast] {
                let point = series.at(time);
                assert_eq!(point.available, end - time);
                assert_eq!(point.ratios(), [0.0, 0.0]);
            }
        }
    }

    #[test]
    fn 完了における残差の垂直落下と先行する直線減少を保存する() {
        let mut report = fixture();
        report.completed.push(RhoCompletion {
            end: 120,
            actual: 10,
            estimate: 20,
            repetitive: false,
        });
        let data = Series::build(&report, &[]);
        assert_eq!(data.at(109).one, 1026);
        assert_eq!(data.at(115).one, 1021);
        let at_completion: Vec<_> = data
            .points
            .iter()
            .filter(|p| p.time == 120)
            .map(|p| p.one)
            .collect();
        assert_eq!(at_completion, vec![1016, 1006]);
        assert_eq!(data.at(120).one, 1006);
    }

    #[test]
    fn 終端後完了分は見積超過で下限ゼロまで減り過去日は終端まで続く() {
        let mut report = fixture();
        report.today = false;
        report.completed.push(RhoCompletion {
            end: 5460,
            actual: 240,
            estimate: 90,
            repetitive: true,
        });
        let data = Series::build(&report, &[]);
        assert_eq!(data.cutoff, report.end);
        assert_eq!(data.at(5220).repeat, 2769);
        assert_eq!(data.at(5400).repeat, 2679);
    }

    #[test]
    fn 分途中の残り時間は利用可能枠で秒ごとに減り拘束枠で横ばいになる() {
        let mut report = fixture();
        report.free_minutes[67] = false;
        let data = Series::build(&report, &[]);
        assert_eq!(data.at(66 * 60).available, 23 * 60);
        assert_eq!(data.at(66 * 60 + 37).available, 23 * 60 - 37);
        for time in [67 * 60, 67 * 60 + 37, 68 * 60] {
            assert_eq!(data.at(time).available, 22 * 60);
        }
        assert_eq!(data.at(68 * 60 + 1).available, 22 * 60 - 1);
        assert_eq!(
            data.at(report.observed).available,
            report.end - report.observed - 60
        );
        assert_eq!(
            data.at(report.observed + 1).available,
            report.end - report.observed - 60 - 1
        );
        assert_eq!(data.cutoff, report.observed);
        assert_eq!(data.at(report.end).time, report.end);
    }

    #[test]
    fn 可処分時間と作業残量が同じ速さで減る区間に分境界の跳ねがない() {
        let report = RhoHistory {
            start: 0,
            end: 180,
            observed: 90,
            today: true,
            free_minutes: vec![true; 3],
            completed: vec![RhoCompletion {
                end: 90,
                actual: 90,
                estimate: 90,
                repetitive: false,
            }],
            forecast: vec![schronu_shared::rho::RhoPlanSegment {
                start: 90,
                end: 180,
                work: 90,
                repetitive: false,
            }],
            one: 90,
            repeat: 0,
            unfinished_count: 1,
            ..fixture()
        };
        let data = Series::build(&report, &[]);
        for time in 0..report.end {
            assert_eq!(data.at(time).ratios(), [1.0, 1.0], "time: {time}");
        }
        let y = format!(",{:.3}", plot_y(1.0));
        assert!(data
            .paths
            .iter()
            .all(|path| path.split('L').all(|point| point.contains(&y))));
        for path in &data.forecast_paths {
            let (final_point, before_end) = path
                .rsplit_once('L')
                .map(|(head, tail)| (tail, head))
                .unwrap();
            assert!(before_end.split('L').all(|point| point.contains(&y)));
            assert_eq!(final_point, "1000.000,130.000");
        }
        assert_eq!(data.at(report.end).ratios(), [0.0, 0.0]);
    }

    #[test]
    fn 拘束のない時間でも残量が容量を使い切れば単発は無限になる() {
        let report = RhoHistory {
            start: 0,
            end: 180,
            observed: 180,
            today: true,
            last_selectable_date: "2026-12-26".into(),
            forecast: vec![],
            one: 10,
            repeat: 0,
            unfinished_count: 1,
            free_minutes: vec![true; 3],
            completed: vec![RhoCompletion {
                end: 150,
                actual: 120,
                estimate: 150,
                repetitive: true,
            }],
        };
        let data = Series::build(&report, &[]);
        assert!(data.at(30).ratios()[1].is_infinite());
        assert!(data.at(40).ratios()[1].is_infinite());
        assert_eq!(data.at(150).ratios()[1], 10. / 30.);
        assert_eq!(data.paths[1].matches('M').count(), 1);
        assert!(data.paths[1].contains(&format!("L{:.3},{:.3}", data.x(150), plot_y(MAX_RATIO))));
        assert!(data.paths[1].contains(&format!("L{:.3},{:.3}", data.x(150), plot_y(10. / 30.))));
    }

    #[test]
    fn 予測は観測値から連続し分割区間と固定枠の作業量だけを消化する() {
        use schronu_shared::rho::RhoPlanSegment;
        let mut report = fixture();
        report.observed = 600;
        report.one = 1200;
        report.repeat = 600;
        report.forecast = vec![
            RhoPlanSegment {
                start: 600,
                end: 900,
                work: 300,
                repetitive: false,
            },
            RhoPlanSegment {
                start: 1200,
                end: 3000,
                work: 600,
                repetitive: true,
            },
            RhoPlanSegment {
                start: 3000,
                end: 3900,
                work: 900,
                repetitive: false,
            },
        ];
        let data = Series::build(&report, &[]);
        assert_eq!(data.at(599).one, 1200);
        assert_eq!((data.at(600).one, data.at(600).repeat), (1200, 600));
        assert_eq!(data.at(750).one, 1050);
        assert_eq!(data.at(900).one, 900);
        assert_eq!(data.at(1100).one, 900);
        assert_eq!(data.at(2100).repeat, 300);
        assert_eq!(data.at(3900).one, 0);
        assert_eq!(data.at(report.end).repeat, 0);
        assert_eq!(data.forecast_from, Some(600));
        assert!(data.forecast_paths.iter().all(|path| !path.is_empty()));
    }

    #[test]
    fn 未来日の初期選択は開始時刻で全区間が予測となる() {
        let mut dom = VirtualDom::new(|| {
            let mut report = fixture();
            report.observed = -3600;
            report.today = false;
            rsx! {RhoGraph{report}}
        });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("06:00:00"));
        assert!(html.contains("rho-forecast-background"));
        assert!(html.contains("rho-line one forecast"));
        assert!(!html.contains("rho-observed"));
        assert!(html.contains("実線 実績"));
        assert!(html.contains("破線 予測"));
    }

    #[test]
    fn 未来日の均等配分は秒丸めを保存し終端後の予定を消さない() {
        use schronu_shared::rho::RhoPlanSegment;
        let mut report = fixture();
        report.today = false;
        report.observed = -1;
        report.one = 100;
        report.repeat = 0;
        report.forecast = vec![
            RhoPlanSegment {
                start: 60,
                end: 180,
                work: 47,
                repetitive: false,
            },
            RhoPlanSegment {
                start: report.end + 60,
                end: report.end + 120,
                work: 53,
                repetitive: false,
            },
        ];
        let data = Series::build(&report, &[]);
        for time in 60..=180 {
            assert_eq!(data.at(time).one, 100 - i128::from(47 * (time - 60) / 120));
        }
        assert_eq!(data.at(report.end).one, 53);
        assert!(data.at(report.end).ratios()[0].is_infinite());
        assert_eq!(data.paths, [String::new(), String::new()]);
    }

    #[test]
    fn 対象のない日を空表示する() {
        let mut dom = VirtualDom::new(|| {
            let mut report = fixture();
            report.unfinished_count = 0;
            report.one = 0;
            report.repeat = 0;
            rsx! {RhoGraph{report}}
        });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("対象タスクなし"));
        assert!(!html.contains("rho-plot"));
    }
}

#[cfg(test)]
mod offline_tests;
