use super::local_time::{jst_logical_date_with_start, local_datetime, JAPAN_UTC_OFFSET_MINUTES};
use super::state::{ActiveTab, ListMode};
use super::time_model::{
    buffer_timing_with_sessions, session_credit_start_epoch_ms, session_timing,
};
use super::view_state::ViewState;
use super::work_sessions::WorkSession;
use crate::{OfflineBundle, OfflineOperation, OfflineOperationKind, ScheduledTaskRow};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod completions;
mod handoff;
use super::completed::CompletionRow;

/// A single IndexedDB value. Queue, projections and timer changes are committed together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct OfflineState {
    pub bundle: OfflineBundle,
    pub sessions: Vec<WorkSession>,
    pub pending: Vec<OfflineOperation>,
    pub conflicts: BTreeMap<String, String>,
    recorded_task_names: BTreeMap<String, String>,
    completed: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    completion_history: BTreeMap<String, CompletionRow>,
    awaiting_refresh: BTreeSet<String>,
    /// Locally unlocked parents and the child completions that still need a receipt.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    unconfirmed_handoffs: BTreeMap<String, BTreeSet<String>>,
    /// The frozen server snapshot does not yet include these locally finished intervals.
    finished_credits: BTreeMap<String, FinishedCredit>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum FinishedCredit {
    Attributed { task_id: String, seconds: i64 },
    Legacy(i64),
}

impl OfflineState {
    pub fn new(bundle: OfflineBundle, sessions: Vec<WorkSession>) -> Self {
        Self {
            bundle,
            sessions,
            pending: Vec::new(),
            conflicts: BTreeMap::new(),
            recorded_task_names: BTreeMap::new(),
            completed: BTreeSet::new(),
            completion_history: BTreeMap::new(),
            awaiting_refresh: BTreeSet::new(),
            unconfirmed_handoffs: BTreeMap::new(),
            finished_credits: BTreeMap::new(),
        }
    }

    pub(crate) fn restore_view(&self, restored: Option<ViewState>, now: i64) -> ViewState {
        let selected = restored
            .as_ref()
            .and_then(ViewState::selected_date)
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let days = &self.bundle.days;
                match (
                    jst_logical_date_with_start(now, self.bundle.snapshot.start_of_day_minutes),
                    days.first_key_value(),
                    days.last_key_value(),
                ) {
                    (Some(day), Some((first, _)), Some((last, _))) => {
                        day.to_string().clamp(first.clone(), last.clone())
                    }
                    _ => self.bundle.snapshot.logical_date.clone(),
                }
            });
        let default_tab = if self.sessions.is_empty() {
            ActiveTab::List
        } else {
            ActiveTab::Session
        };
        let mut view = restored.unwrap_or_else(|| ViewState {
            snapshot: self.bundle.snapshot.clone(),
            list: None,
            selected_logical_date: None,
            list_mode: ListMode::Scheduled,
            active_tab: default_tab,
            task_name_filter: String::new(),
            date_input_text: String::new(),
        });
        if view.active_tab == ActiveTab::Create {
            view.active_tab = ActiveTab::List;
        }
        view.snapshot = self.bundle.snapshot.clone();
        view.list = None;
        view.selected_logical_date = Some(selected);
        view
    }

    pub fn completed(&self, id: &str) -> bool {
        self.completed.contains(id)
    }

    pub fn visible_schedule(&self, date: &str) -> impl Iterator<Item = &ScheduledTaskRow> {
        self.bundle
            .days
            .get(date)
            .into_iter()
            .flatten()
            .filter(|row| {
                row.occurrence.is_projected()
                    || row
                        .task
                        .task_id
                        .as_deref()
                        .is_none_or(|id| !self.completed(id))
            })
    }

    pub fn review_task_name(&self, id: &str) -> Option<&str> {
        self.recorded_task_names
            .get(id)
            .map(String::as_str)
            .or_else(|| {
                self.sessions
                    .iter()
                    .find(|session| session.task_id == id)
                    .map(|session| session.task_name.as_str())
            })
    }

    pub fn needs_review(&self, id: &str) -> bool {
        self.conflicts.contains_key(id)
            || self.awaiting_refresh.contains(id)
            || self.unconfirmed_handoffs.get(id).is_some_and(|children| {
                children
                    .iter()
                    .any(|child| self.conflicts.contains_key(child))
            })
    }

    pub fn can_start(&self, row: &ScheduledTaskRow) -> bool {
        !row.occurrence.is_projected()
            && row.task.task_id.as_deref().is_some_and(|id| {
                self.effective_leaf(id, row.is_leaf)
                    && !self.completed(id)
                    && !self.needs_review(id)
                    && !self.sessions.iter().any(|active| active.task_id == id)
            })
    }

    pub fn start(&mut self, id: &str, now: i64) -> Result<(), &'static str> {
        self.start_if_ready(id, now, 0)
            .then_some(())
            .ok_or("このタスクを開始できません。")
    }

    fn start_if_ready(&mut self, id: &str, now: i64, index: usize) -> bool {
        let task = self
            .bundle
            .days
            .values()
            .flatten()
            .find(|row| row.task.task_id.as_deref() == Some(id) && self.can_start(row))
            .and_then(|row| row.task.actionable_task());
        let Some(task) = task else { return false };
        self.sessions
            .insert(index, WorkSession::from_task(&task, now));
        true
    }

    pub fn finish(
        &mut self,
        id: &str,
        kind: OfflineOperationKind,
        now: i64,
        operation_id: String,
    ) -> Result<(), &'static str> {
        if self.needs_review(id) {
            return Err("同期結果を確認してください。");
        }
        let index = self
            .sessions
            .iter()
            .position(|session| session.task_id == id)
            .ok_or("対象のセッションが見つかりません。")?;
        let session = &self.sessions[index];
        let elapsed_seconds = || {
            now.checked_sub(session.started_at_epoch_ms)
                .filter(|elapsed| *elapsed >= 0)
                .map(|elapsed| elapsed / 1000)
                .ok_or("開始時刻より後に操作してください。")
        };
        let actual = session.actual_work_seconds_at_start;
        let estimate = session.estimated_work_seconds_at_start;
        let (new_actual, new_estimate) = match kind {
            OfflineOperationKind::Split => {
                let seconds = elapsed_seconds()?;
                if !self.bundle.splittable_task_ids.contains(id) || seconds == 0 {
                    return Err("このセッションは分割できません。");
                }
                (actual, estimate - seconds.min(estimate))
            }
            OfflineOperationKind::Record | OfflineOperationKind::Complete => (
                actual
                    .checked_add(elapsed_seconds()?)
                    .ok_or("実績の上限を超えました。")?,
                estimate,
            ),
            OfflineOperationKind::CompleteWithoutRecording => (actual, estimate),
        };
        if kind != OfflineOperationKind::CompleteWithoutRecording {
            let (credit_start, credit_end) =
                protected_interval(session, now, self.bundle.snapshot.start_of_day_minutes);
            let credit = buffer_timing_with_sessions(now, 0, now, &[(credit_start, credit_end)])
                .display_buffer_seconds;
            self.finished_credits.insert(
                operation_id.clone(),
                FinishedCredit::Attributed {
                    task_id: id.to_owned(),
                    seconds: i64::try_from(credit).map_err(|_| "実績の上限を超えました。")?,
                },
            );
        }
        self.recorded_task_names
            .insert(id.to_owned(), session.task_name.clone());
        let operation = OfflineOperation {
            operation_id,
            task_id: id.to_owned(),
            kind,
            started_at_epoch_ms: session.started_at_epoch_ms,
            ended_at_epoch_ms: now,
            expected_actual_work_seconds: actual,
            expected_estimated_work_seconds: (kind == OfflineOperationKind::Split)
                .then_some(estimate),
        };
        if let Some(row) = self.completion_row(&operation, Some(estimate)) {
            self.completion_history
                .insert(operation.operation_id.clone(), row);
        }
        self.pending.push(operation);
        self.sessions.remove(index);
        if kind.is_completion() {
            self.completed.insert(id.to_owned());
            self.start_parent_after_completion(id, now, index);
        }
        for row in
            self.bundle.days.values_mut().flatten().filter(|row| {
                !row.occurrence.is_projected() && row.task.task_id.as_deref() == Some(id)
            })
        {
            row.task.actual_work_seconds = new_actual;
            row.task.estimated_work_seconds = new_estimate;
        }
        Ok(())
    }

    pub fn restart(&mut self, id: &str, now: i64) -> Result<(), &'static str> {
        let session = self
            .sessions
            .iter_mut()
            .find(|s| s.task_id == id)
            .ok_or("対象のセッションが見つかりません。")?;
        session.started_at_epoch_ms = now;
        session.buffer_credit_start_epoch_ms = None;
        Ok(())
    }

    pub fn release(&mut self, id: &str) {
        self.sessions.retain(|s| s.task_id != id);
    }

    pub fn discard_conflict(&mut self, id: &str) {
        if self.conflicts.remove(id).is_none() {
            return;
        }
        self.pending.retain(|op| {
            if op.task_id == id {
                self.finished_credits.remove(&op.operation_id);
                self.completion_history.remove(&op.operation_id);
                false
            } else {
                true
            }
        });
        // Projected actual/estimate can no longer seed fresh work until the next server read.
        self.completed.remove(id);
        self.recorded_task_names.remove(id);
        self.awaiting_refresh.insert(id.to_owned());
        self.confirm_handoff_child(id);
    }

    /// Rebase unrelated tasks to the fresh read, keeping each unsent task at its local projection.
    pub fn rebase(&mut self, mut fresh: OfflineBundle) {
        let pending_ids: BTreeSet<_> = self.pending.iter().map(|op| op.task_id.as_str()).collect();
        let projected: BTreeMap<_, _> = self
            .bundle
            .days
            .values()
            .flatten()
            .filter(|row| !row.occurrence.is_projected())
            .filter_map(|row| {
                let id = row.task.task_id.as_deref()?;
                pending_ids.contains(id).then_some((
                    id,
                    (
                        row.task.actual_work_seconds,
                        row.task.estimated_work_seconds,
                    ),
                ))
            })
            .collect();
        for row in fresh
            .days
            .values_mut()
            .flatten()
            .filter(|r| !r.occurrence.is_projected())
        {
            if let Some((actual, estimate)) =
                row.task.task_id.as_deref().and_then(|id| projected.get(id))
            {
                row.task.actual_work_seconds = *actual;
                row.task.estimated_work_seconds = *estimate;
            }
        }
        self.recorded_task_names
            .retain(|id, _| pending_ids.contains(id.as_str()));
        self.completed
            .retain(|id| pending_ids.contains(id.as_str()));
        self.awaiting_refresh.clear();
        let outstanding: BTreeMap<_, _> = self
            .pending
            .iter()
            .map(|op| (op.operation_id.as_str(), op.task_id.as_str()))
            .collect();
        self.finished_credits.retain(|id, credit| {
            let Some(&task_id) = outstanding.get(id.as_str()) else {
                return false;
            };
            if let FinishedCredit::Legacy(seconds) = credit {
                *credit = FinishedCredit::Attributed {
                    task_id: task_id.to_owned(),
                    seconds: *seconds,
                };
            }
            true
        });
        self.bundle = fresh;
    }

    pub fn display_buffer_seconds(&self, now: i64) -> i128 {
        let snapshot = &self.bundle.snapshot;
        let intervals = self
            .sessions
            .iter()
            .map(|session| {
                protected_interval(session, now, self.bundle.snapshot.start_of_day_minutes)
            })
            .collect::<Vec<_>>();
        buffer_timing_with_sessions(
            snapshot.observed_at_epoch_ms,
            snapshot.buffer_seconds,
            now,
            &intervals,
        )
        .display_buffer_seconds
            + self.finished_buffer_seconds()
    }

    fn finished_buffer_seconds(&self) -> i128 {
        let mut credited_by_task = BTreeMap::new();
        let mut total = 0;
        for credit in self.finished_credits.values() {
            match credit {
                FinishedCredit::Attributed { task_id, seconds } => {
                    let seconds = i128::from(*seconds);
                    total += seconds;
                    if self.completed(task_id) {
                        *credited_by_task.entry(task_id.as_str()).or_insert(0) += seconds;
                    }
                }
                FinishedCredit::Legacy(seconds) => total += i128::from(*seconds),
            }
        }
        // Acknowledged completions still free their original allocation until rebase.
        for id in &self.completed {
            if let Some(&allocated) = self.bundle.buffer_work_seconds_by_task.get(id) {
                let credited = credited_by_task.get(id.as_str()).copied().unwrap_or(0);
                total += (i128::from(allocated) - credited).max(0);
            }
        }
        total
    }

    pub fn prior_day_estimate(&self, now: i64) -> bool {
        jst_logical_date_with_start(now, self.bundle.snapshot.start_of_day_minutes)
            .is_some_and(|date| date.to_string() != self.bundle.snapshot.logical_date)
    }
}

fn protected_interval(
    session: &WorkSession,
    now: i64,
    start_of_day_minutes: u16,
) -> (i64, Option<i64>) {
    let start = session_credit_start_epoch_ms(
        session.started_at_epoch_ms,
        session.start_time_epoch_ms,
        session.pending_until_epoch_ms,
        now,
        &|_| Some(JAPAN_UTC_OFFSET_MINUTES),
        start_of_day_minutes,
    )
    .max(
        session
            .buffer_credit_start_epoch_ms
            .unwrap_or(session.started_at_epoch_ms),
    );
    let timing = session_timing(
        session.started_at_epoch_ms,
        session.estimated_work_seconds_at_start,
        session.actual_work_seconds_at_start,
        now,
    );
    (start, timing.estimated_completion_epoch_ms)
}

pub fn format_jst(epoch: i64, format: &str) -> String {
    format_at_offset(epoch, Some(JAPAN_UTC_OFFSET_MINUTES), format)
}

pub fn format_at_offset(epoch: i64, offset: Option<i32>, format: &str) -> String {
    offset
        .and_then(|minutes| local_datetime(epoch, minutes))
        .map(|dt| dt.format(format).to_string())
        .unwrap_or_else(|| "—".to_owned())
}

#[cfg(test)]
pub(crate) mod tests;
