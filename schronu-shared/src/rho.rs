//! Daily load ratios and the inputs to the Web load history, measured in seconds.
use serde::{Deserialize, Serialize};

/// Returns `[rep ρ, one ρ]`. Empty work has zero load even when capacity is exhausted.
pub fn load_ratios(one_seconds: i128, repeat_seconds: i128, available_seconds: i128) -> [f64; 2] {
    fn ratio(work: i128, capacity: i128) -> f64 {
        if work == 0 {
            0.0
        } else if capacity <= 0 {
            f64::INFINITY
        } else {
            work as f64 / capacity as f64
        }
    }

    [
        ratio(one_seconds + repeat_seconds, available_seconds),
        ratio(one_seconds, available_seconds - repeat_seconds),
    ]
}

pub fn calculate_lq_opt(rho: f64) -> Option<f64> {
    if rho < 1.0 {
        Some(rho / (1.0 - rho))
    } else {
        None
    }
}

/// The three parts of a CLI load equation, also used as wrap points on the Web.
pub fn format_load_equation(
    one_hours: f64,
    repeat_hours: f64,
    free_hours: f64,
    rho: f64,
    lq: Option<f64>,
) -> [String; 3] {
    let sign = if free_hours >= 0.0 { '+' } else { '-' };
    let hours = free_hours.abs().floor() as i64;
    let minutes = ((free_hours.abs() - hours as f64) * 60.0) as i64;
    let work = format!("{one_hours:.2} + {repeat_hours:.2}");
    let lq = lq.map_or_else(|| "inf".to_owned(), |value| format!("{value:.1}"));
    [
        format!("= ({work})"),
        format!("/ ({work} {sign} {hours} {sign} {minutes}/60)"),
        format!("= {rho:4.2}, Lq = {lq}"),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RhoCompletion {
    pub end: i64,
    pub actual: i64,
    pub estimate: i64,
    pub repetitive: bool,
}

/// A work allocation, independent of the duration of a fixed reservation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RhoPlanSegment {
    pub start: i64,
    pub end: i64,
    pub work: i64,
    pub repetitive: bool,
}

/// Original reservations, before clipping away elapsed forecast intervals.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RhoReservation {
    pub task_id: Option<String>,
    pub fixed: bool,
    pub plan: RhoPlanSegment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RhoHistory {
    pub start: i64,
    pub end: i64,
    pub observed: i64,
    pub today: bool,
    pub last_selectable_date: String,
    pub forecast: Vec<RhoPlanSegment>,
    /// None is a legacy snapshot whose reservation constraints are unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reservations: Option<Vec<RhoReservation>>,
    pub completed: Vec<RhoCompletion>,
    /// Per-task budgets and forecast segments for matching device sessions and completions.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tasks: std::collections::BTreeMap<String, RhoTaskPlan>,
    pub one: i64,
    pub repeat: i64,
    pub unfinished_count: usize,
    /// Whether each successive minute from the logical day start is available.
    pub free_minutes: Vec<bool>,
}

/// The original budget can include work outside the graph's time range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RhoTaskPlan {
    pub work: i64,
    pub repetitive: bool,
    /// Positions in this day's history.forecast, including all pieces of a split reservation.
    pub segments: Vec<usize>,
}
