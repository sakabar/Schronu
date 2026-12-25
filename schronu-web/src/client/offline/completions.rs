use super::{format_jst, OfflineState};
use crate::client::completed::{CompletionId, CompletionRow};
use crate::client::local_time::jst_logical_date_with_start;
use crate::client::rho_activity::WorkInterval;
use crate::{OfflineOperation, OfflineOperationKind};
use schronu_shared::rho::RhoTaskPlan;
use std::collections::BTreeMap;

impl OfflineState {
    /// The completed set is rebased only after a new bundle is durable. The history
    /// supplies the clock time even if a sync acknowledgement already removed the operation.
    pub(crate) fn rho_completions(
        &self,
        tasks: &BTreeMap<String, RhoTaskPlan>,
    ) -> Vec<(i64, RhoTaskPlan)> {
        let mut times = BTreeMap::new();
        for row in self.completion_history.values() {
            if let CompletionId::Task(id) = &row.id {
                if self.completed(id) && tasks.contains_key(id) {
                    let time = row.completed_at_epoch_ms.div_euclid(1000);
                    let latest = times.entry(id).or_insert(time);
                    *latest = time.max(*latest);
                }
            }
        }
        times
            .into_iter()
            .map(|(id, time)| (time, tasks[id].clone()))
            .collect()
    }

    /// Supplement the saved graph only with device records not yet in that snapshot.
    pub(crate) fn rho_intervals(
        &self,
        date: chrono::NaiveDate,
        observed: i64,
    ) -> Vec<WorkInterval> {
        self.completion_history
            .iter()
            .filter_map(|(id, row)| {
                let end = row.completed_at_epoch_ms.div_euclid(1000);
                if jst_logical_date_with_start(
                    row.completed_at_epoch_ms,
                    self.bundle.snapshot.start_of_day_minutes,
                ) != Some(date)
                {
                    return None;
                }
                let pending = self.pending.iter().any(|op| &op.operation_id == id);
                if end <= observed
                    && !pending
                    && !self.finished_credits.contains_key(id)
                    && !matches!(&row.id, CompletionId::Task(task) if self.completed(task))
                {
                    return None;
                }
                Some(WorkInterval {
                    start: end.saturating_sub(row.actual_work_seconds?),
                    end,
                    estimate: row.estimated_work_seconds,
                })
            })
            .collect()
    }

    pub(crate) fn completions_on(&self, date: &str) -> Vec<CompletionRow> {
        let Ok(date) = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") else {
            return Vec::new();
        };
        self.completion_history
            .values()
            .filter(|row| {
                jst_logical_date_with_start(
                    row.completed_at_epoch_ms,
                    self.bundle.snapshot.start_of_day_minutes,
                ) == Some(date)
            })
            .cloned()
            .map(|mut row| {
                if row.actual_work_seconds == Some(0) {
                    row.actual_work_seconds = row.estimated_work_seconds;
                }
                row
            })
            .collect()
    }

    /// Materialize older pending operations before a sync checkpoint can remove them.
    pub(crate) fn restore_completion_history(&mut self) {
        for operation in &self.pending {
            if !self
                .completion_history
                .contains_key(&operation.operation_id)
            {
                if let Some(row) = self.completion_row(operation, None) {
                    self.completion_history
                        .insert(operation.operation_id.clone(), row);
                }
            }
        }
    }

    pub(super) fn completion_row(
        &self,
        operation: &OfflineOperation,
        session_estimate: Option<i64>,
    ) -> Option<CompletionRow> {
        use OfflineOperationKind::*;
        if operation.kind == Record {
            return None;
        }
        let id = &operation.task_id;
        let scheduled =
            self.bundle.days.values().flatten().find(|row| {
                !row.occurrence.is_projected() && row.task.task_id.as_ref() == Some(id)
            });
        let name = self
            .review_task_name(id)
            .or_else(|| scheduled.map(|row| row.task.task_name.as_str()))
            .unwrap_or(id);
        let elapsed = || {
            operation
                .ended_at_epoch_ms
                .checked_sub(operation.started_at_epoch_ms)
                .filter(|ms| *ms >= 0)
                .map(|ms| ms / 1000)
        };
        let kind = scheduled.map(|row| row.task_display_kind);
        let (row_id, task_name, actual, estimate, display_kind) = match operation.kind {
            Split => {
                let seconds = elapsed()?;
                let estimate = operation
                    .expected_estimated_work_seconds
                    .map(|expected| expected.min(seconds).max(1));
                let suffix = format_jst(operation.ended_at_epoch_ms, "%Y%m%d-%H%M");
                (
                    CompletionId::OfflineSplit(operation.operation_id.clone()),
                    format!("{name}-{suffix}"),
                    seconds,
                    estimate,
                    kind.filter(|kind| *kind != crate::TaskDisplayKind::Fixed),
                )
            }
            Complete | CompleteWithoutRecording => {
                let actual = if operation.kind == Complete {
                    operation
                        .expected_actual_work_seconds
                        .checked_add(elapsed()?)?
                } else {
                    operation.expected_actual_work_seconds
                };
                let estimate = session_estimate
                    .or_else(|| scheduled.map(|row| row.task.estimated_work_seconds))
                    .map(|seconds| seconds.max(1));
                (
                    CompletionId::Task(id.clone()),
                    name.to_owned(),
                    actual,
                    estimate,
                    kind,
                )
            }
            Record => return None,
        };
        Some(CompletionRow {
            id: row_id,
            task_name,
            project_name: self.bundle.project_names.get(id).cloned(),
            task_display_kind: display_kind,
            completed_at_epoch_ms: operation.ended_at_epoch_ms,
            actual_work_seconds: Some(actual),
            estimated_work_seconds: estimate,
        })
    }
}
