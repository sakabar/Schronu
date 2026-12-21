use super::work_sessions::WorkSession;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct WorkInterval {
    pub start: i64,
    pub end: i64,
    pub estimate: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RhoActivity {
    /// Device sessions with their measured end (or current clock), in epoch seconds.
    pub sessions: Vec<(WorkSession, i64)>,
    pub recorded: Vec<WorkInterval>,
    /// Identity is needed even when a completed task has no forecast segments left.
    pub completed_tasks: std::collections::BTreeSet<String>,
}
