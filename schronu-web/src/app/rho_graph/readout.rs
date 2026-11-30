use super::series::Point;
use dioxus::prelude::*;
use schronu_shared::rho::{calculate_lq_opt, format_load_equation};

pub(super) fn equations(point: Point) -> Element {
    let [rep, one] = point.ratios();
    let one_hours = point.one as f64 / 3600.;
    let repeat_hours = point.repeat as f64 / 3600.;
    let free_hours = point.available as f64 / 3600. - (point.one + point.repeat) as f64 / 3600.;
    let rows = [("rep", repeat_hours, rep), ("one", 0., one)].map(|(name, repeat, rho)| {
        (
            name,
            format_load_equation(one_hours, repeat, free_hours, rho, calculate_lq_opt(rho)),
        )
    });
    rsx! {
        span { class: "rho-equations",
            for (name, [numerator, denominator, result]) in rows {
                span { class: "rho-equation {name}",
                    span { class: "rho-equation-name", "{name} ρ " }
                    span { class: "rho-equation-terms",
                        span { "{numerator} " }
                        span { "{denominator} " }
                        strong { "{result}" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::fixture, RhoGraph};
    use dioxus::prelude::*;
    use schronu_shared::rho::RhoHistory;

    #[test]
    fn 分途中の観測時刻で交点とスライダーの負荷率が一致する() {
        let mut dom = VirtualDom::new(|| {
            let report = RhoHistory {
                end: 180,
                observed: 61,
                one: 119,
                repeat: 0,
                free_minutes: vec![true; 3],
                ..fixture()
            };
            rsx! { RhoGraph { report } }
        });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("ρ=1の交点 06:01"));
        assert!(html.contains("06:01:01"));
        assert_eq!(html.matches("= 1.00, Lq = inf").count(), 2);
    }

    #[test]
    fn 保存した秒数から両方の式と丸める前の負荷率によるlqを描く() {
        let mut dom = VirtualDom::new(|| {
            let report = RhoHistory {
                end: 48_000,
                observed: 0,
                one: 12_420,
                repeat: 32_689,
                free_minutes: vec![true; 800],
                ..fixture()
            };
            rsx! { RhoGraph { report } }
        });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        let (rep, one) = html.split_once("rho-equation one").unwrap();
        for (line, work, result) in [
            (rep, "3.45 + 9.08", "= 0.94, Lq = 15.6"),
            (one, "3.45 + 0.00", "= 0.81, Lq = 4.3"),
        ] {
            assert!(line.contains(&format!("= ({work})")));
            assert!(line.contains(&format!("/ ({work} + 0 + 48/60)")));
            assert!(line.contains(result));
        }
    }
}
