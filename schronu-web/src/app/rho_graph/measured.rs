use crate::client::rho_activity::RhoActivity;
use schronu_shared::rho::{RhoHistory, RhoTaskPlan};
use schronu_shared::work_time::remaining_work_seconds;

pub(super) struct MeasuredTask<'a> {
    pub task_id: &'a str,
    pub started_at_ms: i64,
    pub plan: &'a RhoTaskPlan,
    pub start: i64,
    /// Measurement continues after the remaining budget reaches zero.
    pub end: i64,
    pub budget_end: i64,
}

pub(super) fn measured_tasks<'a>(
    report: &'a RhoHistory,
    activity: &RhoActivity,
) -> Vec<MeasuredTask<'a>> {
    activity
        .sessions
        .iter()
        .filter_map(|(session, end)| {
            let (id, plan) = report.tasks.get_key_value(&session.task_id)?;
            let began = session.started_at_epoch_ms.div_euclid(1000);
            let end = (*end).min(report.end);
            if end < began || end < report.start {
                return None;
            }
            let mut remaining = remaining_work_seconds(
                session.estimated_work_seconds_at_start,
                session.actual_work_seconds_at_start,
            );
            // Future snapshots allocate only this day's portion of a split reservation.
            let start = if report.observed < report.start {
                let start = began.max(report.start);
                remaining = (remaining - i128::from(start - began)).max(0);
                start
            } else {
                began
            };
            let budget = remaining.min(i128::from(plan.work)) as i64;
            Some(MeasuredTask {
                task_id: id,
                started_at_ms: session.started_at_epoch_ms,
                plan,
                start,
                end,
                budget_end: start.saturating_add(budget).min(end),
            })
        })
        .collect()
}
