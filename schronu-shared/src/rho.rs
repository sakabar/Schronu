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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RhoHistory {
    pub start: i64,
    pub end: i64,
    pub observed: i64,
    pub today: bool,
    pub last_selectable_date: String,
    pub forecast: Vec<RhoPlanSegment>,
    pub completed: Vec<RhoCompletion>,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRhoDay {
    #[serde(flatten)]
    pub history: RhoHistory,
    /// Only actual occurrences have task IDs that an offline completion can retire.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tasks: std::collections::BTreeMap<String, RhoTaskPlan>,
}
