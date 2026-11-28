mod series;

use dioxus::prelude::*;
use schronu_shared::rho::RhoHistory;
use series::Series;

fn clock(start: i64, time: i64, seconds: bool) -> String {
    let elapsed = time - start + 6 * 3600;
    if seconds {
        format!(
            "{:02}:{:02}:{:02}",
            elapsed / 3600,
            elapsed % 3600 / 60,
            elapsed % 60
        )
    } else {
        format!("{:02}:{:02}", elapsed / 3600, elapsed % 3600 / 60)
    }
}

fn duration(seconds: i128) -> String {
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

fn ratio(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.2}")
    } else {
        "∞".to_owned()
    }
}

#[component]
pub(super) fn RhoGraph(report: ReadSignal<RhoHistory>) -> Element {
    let series = use_memo(move || Series::build(&report.read()));
    let mut selection = use_signal(|| None::<(i64, i64)>);
    let mut width = use_signal(|| 0.);
    let r = report.read();
    let data = series.read();
    let start = data.start;
    let end = data.end;
    let cutoff = data.cutoff;
    let time = selection()
        .filter(|(day, _)| *day == start)
        .map(|(_, t)| t.clamp(start, cutoff))
        .unwrap_or(cutoff);
    let point = data.at(time);
    let x = data.x(time);
    let observed_x = data.x(cutoff);
    let [rep, one] = point.ratios().map(ratio);
    let pointer = move |evt: PointerEvent| {
        if width() > 0. {
            let fraction = (evt.element_coordinates().x / width()).clamp(0., 1.);
            selection.set(Some((
                start,
                (start + (fraction * (end - start) as f64).round() as i64).min(cutoff),
            )));
        }
    };
    if r.completed.is_empty() && r.unfinished_count == 0 {
        return rsx! {p { "対象タスクなし" }};
    }
    rsx! {
        figure { class:"rho-graph",
            figcaption { span {class:"rho-key rep","rep ρ (全体)"} span {class:"rho-key one","one ρ (単発)"} }
            div {class:"rho-axes",
                div {class:"rho-scale",aria_label:"ρ",
                    for (label,coord) in [("∞",4.),(">1",16.),("1.0",30.),("0.7",60.),("0.0",130.)] {
                        span {style:"top:{coord/136.*100.}%", "{label}"}
                    }
                }
                div {class:"rho-plot",
                    onresize:move |evt| if let Ok(size)=evt.get_content_box_size(){width.set(size.width);},
                    onpointermove:pointer, onpointerdown:pointer,
                    svg { view_box:"0 0 1000 136", preserve_aspect_ratio:"none", role:"img", "aria-label":"時刻別の全体と単発のρ",
                        rect {class:"rho-green",x:"0",y:"60",width:"1000",height:"70"}
                        for level in [30,60,130] {line {class:"rho-grid",x1:"0",x2:"1000",y1:"{level}",y2:"{level}"}}
                        RhoPaths { series }
                        if r.today {line {class:"rho-observed",x1:"{observed_x}",x2:"{observed_x}",y1:"0",y2:"130"}}
                        if time!=cutoff || !r.today {line {class:"rho-selected",x1:"{x}",x2:"{x}",y1:"0",y2:"130"}}
                    }
                }
                div {class:"rho-times",
                    for t in [start,(start+end)/2,end] {span {"{clock(start,t,false)}"}}
                }
            }
            label {class:"rho-time-picker","時刻"
                input {r#type:"range",min:"{start}",max:"{cutoff}",step:"1",value:"{time}",aria_valuetext:clock(start,time,true),
                    oninput:move |e| if let Ok(t)=e.value().parse(){selection.set(Some((start,t)))}
                }
            }
            output {class:"rho-readout",
                strong {"{clock(start,time,true)}"}
                span {"rep ρ {rep}"} span {"one ρ {one}"}
                span {"単発残量 {duration(point.one)}"} span {"反復残量 {duration(point.repeat)}"}
                span {"残り利用可能時間 {duration(i128::from(point.available))}"}
            }
        }
    }
}

#[component]
fn RhoPaths(series: Memo<Series>) -> Element {
    let data = series.read();
    rsx! {
        path {class:"rho-line rep", d:"{data.paths[0]}"}
        path {class:"rho-line one", d:"{data.paths[1]}"}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use schronu_shared::rho::RhoCompletion;

    fn fixture() -> RhoHistory {
        RhoHistory {
            start: 0,
            end: 90 * 60,
            observed: 66 * 60 + 37,
            today: true,
            completed: vec![],
            one: 1006,
            repeat: 2679,
            unfinished_count: 2,
            free_minutes: vec![true; 90],
        }
    }

    #[test]
    fn 観測時点の有限超過と単発無限を区別して表示する() {
        let mut dom = VirtualDom::new(|| rsx! {RhoGraph {report:fixture()}});
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        for label in [
            "rep ρ 2.67",
            "one ρ ∞",
            "0:16:46",
            "0:44:39",
            "0:23:00",
            "rho-observed",
        ] {
            assert!(html.contains(label), "{label}: {html}");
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
        let data = Series::build(&report);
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
        let data = Series::build(&report);
        assert_eq!(data.cutoff, report.end);
        assert_eq!(data.at(5220).repeat, 2769);
        assert_eq!(data.at(5400).repeat, 2679);
    }

    #[test]
    fn 分途中の残り時間は拘束枠と暦の丸めを適用する() {
        let mut report = fixture();
        report.free_minutes[67] = false;
        let data = Series::build(&report);
        assert_eq!(data.at(66 * 60).available, 23 * 60);
        assert_eq!(data.at(66 * 60 + 37).available, 23 * 60);
        assert_eq!(data.cutoff, report.observed);
        assert_eq!(data.at(report.end).time, report.observed);
    }

    #[test]
    fn 分の途中に単発の無限区間から有限超過を経て通常域に戻る() {
        let report = RhoHistory {
            start: 0,
            end: 180,
            observed: 60,
            today: true,
            one: 10,
            repeat: 0,
            unfinished_count: 1,
            free_minutes: vec![true; 3],
            completed: vec![RhoCompletion {
                end: 150,
                actual: 150,
                estimate: 150,
                repetitive: true,
            }],
        };
        let data = Series::build(&report);
        assert!(data.at(30).ratios()[1].is_infinite());
        assert_eq!(data.at(31).ratios()[1], 10.);
        assert_eq!(data.at(40).ratios()[1], 1.);
        assert!(data.paths[1].contains(&format!("M{:.3},16.000", data.x(31))));
        assert!(data.paths[1].contains(&format!("M{:.3},30.000", data.x(40))));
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
