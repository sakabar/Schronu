use chrono::Weekday;

pub(super) fn format_unsigned(seconds: i64) -> String {
    let minutes = seconds.max(0) / 60;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

// First matching minimum wins. Keep the bands in descending order and end at 0.
const PROBABILITY_COLOR_BANDS: &[(u8, &str)] = &[(50, "var(--red)"), (0, "var(--green-dark)")];

pub(super) fn probability_color(percent: Option<u8>) -> Option<&'static str> {
    let percent = percent?;
    PROBABILITY_COLOR_BANDS
        .iter()
        .find(|&&(minimum, _)| percent >= minimum)
        .map(|&(_, color)| color)
}

pub(super) fn weekday_class(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Sat => "load-weekday is-saturday",
        Weekday::Sun => "load-weekday is-sunday",
        _ => "load-weekday",
    }
}

pub(super) fn weekday_jp(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "月",
        Weekday::Tue => "火",
        Weekday::Wed => "水",
        Weekday::Thu => "木",
        Weekday::Fri => "金",
        Weekday::Sat => "土",
        Weekday::Sun => "日",
    }
}
