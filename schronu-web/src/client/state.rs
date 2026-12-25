mod all_tasks;
mod diagnostics;
mod load;
mod read_state;
mod repetition_skip;
mod session_state;

use super::carry_lock::{load_carry_lock, CarryLockMode, CarryLockState};
use super::date_buttons::LogicalDateButton;
pub use super::effect::ClientEffect;
pub use super::invocation::{Operation, ServerActionInvocation};
use super::local_time::JAPAN_UTC_OFFSET_MINUTES;
use super::safety_state::{load_mutation_safety, MutationSafetyState};
use super::time_model::{
    buffer_timing_with_sessions, session_credit_start_epoch_ms, session_timing,
};
use super::view_state::ViewState;
use super::work_sessions::{
    load_work_sessions, unavailable_state, KeyValueStorage, StorageError, WorkSession,
    WorkSessionsState,
};
use crate::{CompletedTaskReport, CompletedTaskRow, ScheduledTaskRow, ServerSnapshot, WebError};
pub use all_tasks::{AllTasksStatus, ListSelection};
use diagnostics::DiagnosticsState;
pub use diagnostics::DisplayError;
#[cfg(any(feature = "web", feature = "server"))]
pub(crate) use load::RhoViewState;
use read_state::ReadState;
use serde::{Deserialize, Deserializer, Serialize};
use session_state::SessionState;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActiveTab {
    Session,
    List,
    Create,
    Load,
}

impl ActiveTab {
    #[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
    pub(crate) fn returns_to_list_after_session_removal(
        self,
        previous: usize,
        current: usize,
    ) -> bool {
        self == Self::Session && previous > 0 && current == 0
    }
}

impl<'de> Deserialize<'de> for ActiveTab {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let tab = String::deserialize(deserializer)?;
        Ok(match tab.as_str() {
            "session" => Self::Session,
            "list" => Self::List,
            "create" => Self::Create,
            "load" => Self::Load,
            _ => Self::Session,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListMode {
    #[default]
    Scheduled,
    Completed,
}

impl ListMode {
    pub(crate) fn for_selected_date(selected: Option<&str>, today: &str) -> Self {
        let past = selected
            .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
            .zip(chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d").ok())
            .is_some_and(|(selected, today)| selected < today);
        if past {
            Self::Completed
        } else {
            Self::Scheduled
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServerFailure {
    Operation(WebError),
    Transport(String),
}

pub struct ClientState {
    active_tab: ActiveTab,
    read: ReadState,
    load: load::LoadState,
    all_tasks: all_tasks::AllTasksState,
    sessions: SessionState,
    diagnostics: DiagnosticsState,
    carry_lock: CarryLockState,
    tick_now_epoch_ms: i64,
    view_state_warning: Option<String>,
    refresh_list_after_bootstrap: bool,
}

impl ClientState {
    fn new(
        work_sessions: WorkSessionsState,
        mutation_safety: MutationSafetyState,
        carry_lock: CarryLockState,
        tick_now_epoch_ms: i64,
    ) -> Self {
        Self {
            active_tab: ActiveTab::Session,
            read: ReadState::new(),
            load: load::LoadState::new(),
            all_tasks: all_tasks::AllTasksState::new(),
            sessions: SessionState::new(work_sessions, mutation_safety),
            diagnostics: DiagnosticsState::new(),
            carry_lock,
            tick_now_epoch_ms,
            view_state_warning: None,
            refresh_list_after_bootstrap: false,
        }
    }

    fn invalidate_task_caches(&mut self) {
        self.invalidate_load_requests();
        self.invalidate_all_tasks();
    }

    pub fn active_tab(&self) -> ActiveTab {
        self.active_tab
    }

    pub fn sessions(&self) -> &[WorkSession] {
        self.sessions.work_sessions.sessions()
    }

    pub fn storage_warnings(&self) -> &[String] {
        self.sessions.work_sessions.warnings()
    }

    pub fn all_storage_warnings(&self) -> Vec<String> {
        self.storage_warnings()
            .iter()
            .cloned()
            .chain(self.carry_lock.warning().map(str::to_owned))
            .chain(self.view_state_warning.iter().cloned())
            .collect()
    }

    pub fn carry_lock_mode(&self) -> CarryLockMode {
        self.carry_lock.mode()
    }

    pub fn carry_lock_locked(&self) -> bool {
        self.carry_lock.mode() == CarryLockMode::Locked
    }

    pub fn enable_carry_lock<S: KeyValueStorage>(&mut self, storage: &S) -> ClientEffect {
        self.carry_lock.enable(storage);
        ClientEffect::None
    }

    pub fn arm_carry_lock(&mut self, monotonic_now_ms: u64) -> ClientEffect {
        self.carry_lock.arm(monotonic_now_ms);
        ClientEffect::None
    }

    pub fn relock_carry_lock(&mut self) -> ClientEffect {
        self.carry_lock.relock();
        ClientEffect::None
    }

    pub fn disable_carry_lock<S: KeyValueStorage>(&mut self, storage: &S) -> ClientEffect {
        self.carry_lock.disable(storage);
        ClientEffect::None
    }

    #[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
    pub(crate) fn observe_carry_lock_time(&mut self, monotonic_now_ms: u64) {
        self.carry_lock.observe_monotonic_time(monotonic_now_ms);
    }

    #[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
    pub(crate) fn authorize_carry_lock_mutation(&mut self, monotonic_now_ms: u64) -> bool {
        self.carry_lock.authorize_mutation(monotonic_now_ms)
    }

    pub fn storage_write_blocked(&self) -> bool {
        self.sessions.work_sessions.write_blocked()
    }

    pub fn snapshot(&self) -> Option<&ServerSnapshot> {
        self.read.snapshot.as_ref()
    }

    pub fn date_buttons(&self) -> &[LogicalDateButton] {
        &self.read.date_buttons
    }

    pub fn selected_logical_date(&self) -> Option<&str> {
        self.read.selected_logical_date.as_deref()
    }

    pub fn scheduled_rows(&self) -> &[ScheduledTaskRow] {
        &self.read.scheduled_rows
    }

    pub fn completed_rows(&self) -> &[CompletedTaskRow] {
        self.completed_report()
            .map_or(&[], |report| report.rows.as_slice())
    }

    pub fn completed_report(&self) -> Option<&CompletedTaskReport> {
        self.read
            .completed_report
            .as_ref()
            .map(|(_, report)| report)
    }

    pub fn list_mode(&self) -> ListMode {
        self.read.list_mode
    }

    pub fn has_scheduled_list(&self) -> bool {
        self.read.has_list && self.read.list_mode == ListMode::Scheduled
    }

    pub fn has_completed_list(&self) -> bool {
        self.read.has_list
            && self.read.list_mode == ListMode::Completed
            && self
                .read
                .completed_report
                .as_ref()
                .is_some_and(|(date, _)| self.selected_logical_date() == Some(date.as_str()))
    }

    pub fn has_active_list(&self) -> bool {
        self.has_scheduled_list() || self.has_completed_list()
    }

    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    pub(crate) fn restore_view_state(&mut self, view_state: &ViewState) {
        self.active_tab = view_state.active_tab;
        self.read.selected_logical_date = view_state.selected_date().map(str::to_owned);
        self.read.list_mode = view_state.list_mode;
        self.read.date_buttons = super::date_buttons::logical_date_buttons_for_mode(
            &view_state.snapshot.logical_date,
            view_state.list_mode,
        )
        .unwrap_or_default();
        self.read.snapshot = Some(view_state.snapshot.clone());
        if let Some(list) = &view_state.list {
            match list {
                super::view_state::StoredActiveList::Scheduled { rows, .. } => {
                    self.read.list_mode = ListMode::Scheduled;
                    self.read.scheduled_rows = rows.clone();
                }
                super::view_state::StoredActiveList::Completed {
                    logical_date,
                    rows,
                    in_progress_actual_work_seconds,
                    total_actual_work_seconds,
                    available_seconds,
                    recorded_percentage,
                } => {
                    self.read.list_mode = ListMode::Completed;
                    self.read.completed_report = Some((
                        logical_date.clone(),
                        CompletedTaskReport {
                            rows: rows.clone(),
                            in_progress_actual_work_seconds: *in_progress_actual_work_seconds,
                            total_actual_work_seconds: *total_actual_work_seconds,
                            available_seconds: *available_seconds,
                            recorded_percentage: *recorded_percentage,
                        },
                    ));
                }
            }
            self.read.has_list = true;
        }
    }

    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    pub(crate) fn set_view_state_warning(&mut self, warning: Option<String>) {
        self.view_state_warning = warning;
    }

    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    pub(crate) fn require_list_after_bootstrap(&mut self) {
        self.refresh_list_after_bootstrap = true;
    }

    pub fn display_error(&self) -> Option<&DisplayError> {
        self.diagnostics.display_error.as_ref()
    }

    pub fn tick_now_epoch_ms(&self) -> i64 {
        self.tick_now_epoch_ms
    }

    pub fn auto_session_empty(&self) -> bool {
        self.read.auto_session_empty
    }

    pub fn auto_session_in_flight(&self) -> bool {
        self.read.auto_session_in_flight
    }

    pub fn is_session_in_flight(&self, task_id: &str) -> bool {
        self.sessions.in_flight_task_ids.contains(task_id)
    }

    pub(crate) fn session_stopped_at_epoch_ms(&self, task_id: &str) -> Option<i64> {
        self.sessions
            .pending_mutations
            .values()
            .find(|pending| pending.invocation.task_id() == Some(task_id))
            .map(|pending| pending.ended_at_epoch_ms)
            .or_else(|| {
                self.sessions
                    .completion_conflicts
                    .get(task_id)
                    .map(|conflict| conflict.ended_at_epoch_ms)
            })
            .or_else(|| {
                self.sessions
                    .uncertain_stopped_at_epoch_ms
                    .get(task_id)
                    .copied()
            })
    }

    pub(crate) fn completion_conflict(
        &self,
        task_id: &str,
    ) -> Option<&session_state::CompletionConflict> {
        self.sessions.completion_conflicts.get(task_id)
    }

    pub fn is_session_manual_check_blocked(&self, task_id: &str) -> bool {
        self.sessions
            .manual_check_blocked_task_ids
            .contains(task_id)
    }

    pub fn is_session_committed_blocked(&self, task_id: &str) -> bool {
        self.sessions.committed_blocked_task_ids.contains(task_id)
    }

    pub fn mutation_globally_blocked(&self) -> bool {
        self.sessions.mutation_globally_blocked
    }

    pub fn mutation_safety_warning(&self) -> Option<&'static str> {
        self.sessions
            .mutation_globally_blocked
            .then_some("repositoryの状態を手動確認するまで、変更操作は停止されています。")
    }

    pub fn can_confirm_repository_checked(&self) -> bool {
        self.sessions.mutation_globally_blocked && self.sessions.pending_mutations.is_empty()
    }

    pub fn display_actual_work_seconds(&self, task_id: &str) -> Option<i64> {
        self.sessions
            .committed_actual_work_seconds
            .get(task_id)
            .copied()
            .or_else(|| {
                self.sessions()
                    .iter()
                    .find(|session| session.task_id == task_id)
                    .map(|session| session.actual_work_seconds_at_start)
            })
    }

    fn buffer_protected_intervals(
        &self,
        session: &WorkSession,
        credit_start_epoch_ms: i64,
    ) -> Vec<(i64, Option<i64>)> {
        let estimated_completion_epoch_ms = session_timing(
            session.started_at_epoch_ms,
            session.estimated_work_seconds_at_start,
            session.actual_work_seconds_at_start,
            session.started_at_epoch_ms,
        )
        .estimated_completion_epoch_ms;
        if let Some(conflict) = self.sessions.completion_conflicts.get(&session.task_id) {
            if estimated_completion_epoch_ms.is_none_or(|estimated_completion| {
                conflict.ended_at_epoch_ms <= estimated_completion
            }) {
                return vec![(credit_start_epoch_ms.min(conflict.ended_at_epoch_ms), None)];
            }
            return vec![
                (credit_start_epoch_ms, estimated_completion_epoch_ms),
                (conflict.ended_at_epoch_ms, None),
            ];
        }
        let stopped_at_epoch_ms = self.session_stopped_at_epoch_ms(&session.task_id);
        let protected_until_epoch_ms = match (estimated_completion_epoch_ms, stopped_at_epoch_ms) {
            (Some(estimated_completion), Some(stopped_at)) => {
                Some(estimated_completion.min(stopped_at))
            }
            (Some(estimated_completion), None) => Some(estimated_completion),
            (None, stopped_at) => stopped_at,
        };
        vec![(credit_start_epoch_ms, protected_until_epoch_ms)]
    }

    pub fn display_buffer_seconds(&self) -> Option<i128> {
        self.display_buffer_seconds_with(|_| Some(JAPAN_UTC_OFFSET_MINUTES))
    }

    fn display_buffer_seconds_with(&self, offset_at: impl Fn(i64) -> Option<i32>) -> Option<i128> {
        let snapshot = self.snapshot()?;
        let snapshot_elapsed = buffer_timing_with_sessions(
            snapshot.observed_at_epoch_ms,
            0,
            self.tick_now_epoch_ms,
            &[],
        )
        .snapshot_elapsed_seconds;
        let mut frozen_credit_seconds = 0;
        let session_intervals: Vec<_> = self
            .sessions()
            .iter()
            .filter(|session| !self.is_session_committed_blocked(&session.task_id))
            .flat_map(|session| {
                let credit_start = session_credit_start_epoch_ms(
                    session.started_at_epoch_ms,
                    session.start_time_epoch_ms,
                    session.pending_until_epoch_ms,
                    self.tick_now_epoch_ms,
                    &offset_at,
                    snapshot.start_of_day_minutes,
                );
                let credit_start = credit_start.max(
                    session
                        .buffer_credit_start_epoch_ms
                        .unwrap_or(session.started_at_epoch_ms),
                );
                let intervals = self.buffer_protected_intervals(session, credit_start);
                if credit_start > session.started_at_epoch_ms {
                    if let Some(conflict) = self.sessions.completion_conflicts.get(&session.task_id)
                    {
                        // Freeze the already rounded value at click. Rounding an interval
                        // from a fractional click independently would make it oscillate by 1s.
                        let at_click = buffer_timing_with_sessions(
                            snapshot.observed_at_epoch_ms,
                            0,
                            conflict.ended_at_epoch_ms,
                            &intervals,
                        );
                        frozen_credit_seconds +=
                            at_click.display_buffer_seconds + i128::from(snapshot_elapsed);
                        return Vec::new();
                    }
                }
                intervals
            })
            .collect();
        let timing = buffer_timing_with_sessions(
            snapshot.observed_at_epoch_ms,
            snapshot.buffer_seconds,
            self.tick_now_epoch_ms,
            &session_intervals,
        );
        Some(timing.display_buffer_seconds + frozen_credit_seconds)
    }

    #[cfg(any(
        all(test, any(feature = "web", feature = "server")),
        all(feature = "web", target_arch = "wasm32")
    ))]
    pub(crate) fn show_today_schedule(&mut self) -> ClientEffect {
        let date = self
            .snapshot()
            .map(|snapshot| snapshot.logical_date.clone());
        date.map_or(ClientEffect::None, |date| self.show_schedule(&date))
    }

    #[cfg(any(
        all(test, any(feature = "web", feature = "server")),
        all(feature = "web", target_arch = "wasm32")
    ))]
    pub(crate) fn show_schedule(&mut self, date: &str) -> ClientEffect {
        self.active_tab = ActiveTab::List;
        if self.read.list_mode != ListMode::Scheduled {
            self.read.has_list = false;
        }
        self.read.list_mode = ListMode::Scheduled;
        self.read.list_stale_after_create = false;
        self.read.completed_report = None;
        self.all_tasks.selection = ListSelection::Date;
        if let Some(snapshot) = self.snapshot() {
            self.read.date_buttons = super::date_buttons::logical_date_buttons_for_mode(
                &snapshot.logical_date,
                ListMode::Scheduled,
            )
            .unwrap_or_default();
        }
        self.select_logical_date(date)
    }

    pub(crate) fn list_mode_on_entry(&self) -> ListMode {
        self.snapshot().map_or(ListMode::Scheduled, |snapshot| {
            ListMode::for_selected_date(self.selected_logical_date(), &snapshot.logical_date)
        })
    }

    pub fn switch_tab(&mut self, tab: ActiveTab) -> ClientEffect {
        let entering_list = self.active_tab != ActiveTab::List && tab == ActiveTab::List;
        self.active_tab = tab;
        if entering_list && self.read.list_mode != self.list_mode_on_entry() {
            self.read.list_stale_after_create = false;
            // An automatic return keeps the selected date even from the all-tasks view.
            self.all_tasks.selection = ListSelection::Date;
            self.switch_list_mode(self.list_mode_on_entry())
        } else if entering_list && self.read.list_stale_after_create {
            self.read.list_stale_after_create = false;
            self.request_selected_or_current_list()
        } else {
            ClientEffect::None
        }
    }

    pub fn tick(&mut self, now_epoch_ms: i64) -> ClientEffect {
        self.tick_now_epoch_ms = now_epoch_ms;
        ClientEffect::None
    }
}

pub fn load_client_state<S: KeyValueStorage>(
    storage: &S,
    tick_now_epoch_ms: i64,
) -> Result<ClientState, StorageError> {
    Ok(ClientState::new(
        load_work_sessions(storage)?,
        load_mutation_safety(storage)?,
        load_carry_lock(storage),
        tick_now_epoch_ms,
    ))
}

pub fn load_client_state_for_ui<S: KeyValueStorage>(
    storage: &S,
    tick_now_epoch_ms: i64,
) -> ClientState {
    let work_sessions = load_work_sessions(storage).unwrap_or_else(|_| unavailable_state());
    let mutation_safety =
        load_mutation_safety(storage).unwrap_or_else(|_| MutationSafetyState::blocked());
    ClientState::new(
        work_sessions,
        mutation_safety,
        load_carry_lock(storage),
        tick_now_epoch_ms,
    )
}
