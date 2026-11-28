//! One logical day's inputs to the Web load history, measured in seconds.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RhoCompletion {
    pub end: i64,
    pub actual: i64,
    pub estimate: i64,
    pub repetitive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RhoHistory {
    pub start: i64,
    pub end: i64,
    pub observed: i64,
    pub today: bool,
    pub completed: Vec<RhoCompletion>,
    pub one: i64,
    pub repeat: i64,
    pub unfinished_count: usize,
    /// Whether each successive minute from the logical day start is available.
    pub free_minutes: Vec<bool>,
}
