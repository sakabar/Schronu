use super::session_state::keeps_safety_marker;
use super::*;
use crate::client::date_buttons::logical_date_buttons_for_mode;
use crate::{
    CompletedTaskReport, CreateTaskRequest, CreateTaskResult, DeferPlan, DeferTaskRequest,
    ListCompletedTasksRequest, ListTasksRequest, SessionTask, WebSuccess,
};

pub(super) struct ReadState {
    pub(super) snapshot: Option<ServerSnapshot>,
    pub(super) date_buttons: Vec<LogicalDateButton>,
    pub(super) selected_logical_date: Option<String>,
    pub(super) list_mode: ListMode,
    pub(super) scheduled_rows: Vec<ScheduledTaskRow>,
    pub(super) completed_report: Option<(String, CompletedTaskReport)>,
    pub(super) has_list: bool,
    pub(super) auto_session_empty: bool,
    pub(super) auto_session_in_flight: bool,
    pub(super) next_request_id: u64,
    pub(super) latest_bootstrap_request_id: Option<u64>,
    pub(super) latest_list_request_id: Option<u64>,
    pub(super) latest_completed_list_request_id: Option<u64>,
    pub(super) latest_auto_request_id: Option<u64>,
    pub(super) pending_repetition_skip: Option<(u64, crate::RepetitionSkipRequest)>,
    pub(super) pending_defer_task: Option<(u64, DeferTaskRequest)>,
    pub(super) pending_create_task: Option<(u64, CreateTaskRequest)>,
    pub(super) list_stale_after_create: bool,
    requested_active_date: Option<String>,
}

impl ReadState {
    pub(super) fn new() -> Self {
        Self {
            snapshot: None,
            date_buttons: Vec::new(),
            selected_logical_date: None,
            list_mode: ListMode::Scheduled,
            scheduled_rows: Vec::new(),
            completed_report: None,
            has_list: false,
            auto_session_empty: false,
            auto_session_in_flight: false,
            next_request_id: 1,
            latest_bootstrap_request_id: None,
            latest_list_request_id: None,
            latest_completed_list_request_id: None,
            latest_auto_request_id: None,
            pending_repetition_skip: None,
            pending_defer_task: None,
            pending_create_task: None,
            list_stale_after_create: false,
            requested_active_date: None,
        }
    }
}

impl ClientState {
    #[cfg(any(
        all(test, any(feature = "web", feature = "server")),
        all(feature = "web", target_arch = "wasm32")
    ))]
    pub(crate) fn pending_create_task(&self, request_id: u64) -> Option<&CreateTaskRequest> {
        self.read
            .pending_create_task
            .as_ref()
            .filter(|(expected_id, _)| *expected_id == request_id)
            .map(|(_, request)| request)
    }

    pub fn request_create_task<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        request: CreateTaskRequest,
    ) -> ClientEffect {
        if self.sessions.mutation_globally_blocked
            || !self.sessions.pending_mutations.is_empty()
            || self.read.pending_repetition_skip.is_some()
            || self.read.pending_defer_task.is_some()
            || self.read.pending_create_task.is_some()
        {
            return ClientEffect::None;
        }
        let Some(request_id) = self.allocate_read_request_id() else {
            return ClientEffect::None;
        };
        if self.sessions.mutation_safety.arm(storage).is_err() {
            self.record_local_result(None, false);
            return ClientEffect::None;
        }
        self.read.pending_create_task = Some((request_id, request.clone()));
        ClientEffect::CreateTask {
            request_id,
            request,
        }
    }

    pub fn apply_create_task_result<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        request_id: u64,
        result: Result<WebSuccess<CreateTaskResult>, ServerFailure>,
    ) -> ClientEffect {
        let Some((expected_id, request)) = self.read.pending_create_task.take() else {
            return ClientEffect::None;
        };
        let invocation = ServerActionInvocation::CreateTask(request.clone());
        if expected_id != request_id {
            self.read.pending_create_task = Some((expected_id, request));
            return ClientEffect::None;
        }
        match result {
            Ok(success) => {
                self.record_server_success(invocation);
                if !self.finish_mutation_safety(storage, false) {
                    self.sessions.mutation_globally_blocked = true;
                }
                self.invalidate_task_caches();
                self.read.latest_list_request_id = None;
                self.read.latest_completed_list_request_id = None;
                self.read.has_list = false;
                self.read.scheduled_rows.clear();
                self.read.completed_report = None;
                self.read.list_stale_after_create = true;
                self.all_tasks.selection = ListSelection::Date;
                let _ = self.apply_snapshot_metadata(success.snapshot);
            }
            Err(error) => {
                let keep_safety = keeps_safety_marker(&error);
                if keep_safety {
                    self.sessions.mutation_globally_blocked = true;
                }
                self.record_server_failure(invocation, error);
                if !self.finish_mutation_safety(storage, keep_safety) && !keep_safety {
                    self.sessions.mutation_globally_blocked = true;
                }
            }
        }
        ClientEffect::None
    }

    pub fn request_bootstrap(&mut self) -> ClientEffect {
        let Some(request_id) = self.allocate_read_request_id() else {
            return ClientEffect::None;
        };
        self.supersede_list_refresh();
        self.read.latest_bootstrap_request_id = Some(request_id);
        ClientEffect::Bootstrap { request_id }
    }

    pub fn request_list(&mut self, logical_date: &str) -> ClientEffect {
        let Some(request_id) = self.allocate_read_request_id() else {
            return ClientEffect::None;
        };
        self.supersede_list_refresh();
        self.read.latest_list_request_id = Some(request_id);
        ClientEffect::ListTasks {
            request_id,
            request: ListTasksRequest {
                logical_date: logical_date.to_owned(),
            },
        }
    }

    pub fn request_completed_list(&mut self, logical_date: &str) -> ClientEffect {
        let Some(request_id) = self.allocate_read_request_id() else {
            return ClientEffect::None;
        };
        self.supersede_list_refresh();
        self.read.latest_completed_list_request_id = Some(request_id);
        ClientEffect::ListCompletedTasks {
            request_id,
            request: ListCompletedTasksRequest {
                logical_date: logical_date.to_owned(),
            },
        }
    }

    pub fn request_active_list(&mut self, logical_date: &str) -> ClientEffect {
        let effect = match self.read.list_mode {
            ListMode::Scheduled => self.request_list(logical_date),
            ListMode::Completed => self.request_completed_list(logical_date),
        };
        if effect != ClientEffect::None {
            if self.selected_logical_date() != Some(logical_date) {
                self.read.scheduled_rows.clear();
                self.read.has_list = false;
            }
            self.read.selected_logical_date = Some(logical_date.to_owned());
            self.read.requested_active_date = Some(logical_date.to_owned());
        }
        effect
    }

    pub(super) fn supersede_list_refresh(&mut self) {
        self.read.latest_bootstrap_request_id = None;
        self.read.latest_list_request_id = None;
        self.read.latest_completed_list_request_id = None;
        self.read.requested_active_date = None;
        self.cancel_all_tasks_request();
        self.invalidate_load_requests();
    }

    pub fn switch_list_mode(&mut self, mode: ListMode) -> ClientEffect {
        if self.read.list_mode == mode {
            return ClientEffect::None;
        }
        let from_all = self.all_tasks.selection == ListSelection::All;
        self.read.list_mode = mode;
        self.all_tasks.selection = ListSelection::Date;
        if let Some(snapshot) = self.read.snapshot.as_ref() {
            self.read.date_buttons =
                logical_date_buttons_for_mode(&snapshot.logical_date, mode).unwrap_or_default();
        }
        let logical_date = if from_all && mode == ListMode::Completed {
            self.read
                .snapshot
                .as_ref()
                .map(|snapshot| snapshot.logical_date.clone())
        } else {
            self.read.selected_logical_date.clone().or_else(|| {
                self.read
                    .snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.logical_date.clone())
            })
        };
        self.read.has_list = false;
        logical_date.map_or(ClientEffect::None, |date| self.request_active_list(&date))
    }

    pub fn request_auto_session(&mut self) -> ClientEffect {
        self.request_auto_session_with_minutes(None)
    }

    pub fn request_auto_session_with_minutes(&mut self, max_minutes: Option<i64>) -> ClientEffect {
        if self.read.auto_session_in_flight {
            return ClientEffect::None;
        }
        let Some(request_id) = self.allocate_read_request_id() else {
            return ClientEffect::None;
        };
        self.read.latest_auto_request_id = Some(request_id);
        self.read.auto_session_in_flight = true;
        ClientEffect::AutoSession {
            request_id,
            max_minutes,
        }
    }

    pub fn request_defer_task<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        task_id: &str,
        selected_logical_date: &str,
        expected_plan: DeferPlan,
    ) -> ClientEffect {
        if self.sessions.mutation_globally_blocked
            || !self.sessions.pending_mutations.is_empty()
            || self.read.pending_repetition_skip.is_some()
            || self.read.pending_defer_task.is_some()
            || self.read.pending_create_task.is_some()
            || self
                .sessions()
                .iter()
                .any(|session| session.task_id == task_id)
        {
            return ClientEffect::None;
        }
        let Some(request_id) = self.allocate_read_request_id() else {
            return ClientEffect::None;
        };
        if self.sessions.mutation_safety.arm(storage).is_err() {
            self.record_local_result(Some(task_id), false);
            return ClientEffect::None;
        }
        let request = DeferTaskRequest {
            task_id: task_id.to_owned(),
            selected_logical_date: selected_logical_date.to_owned(),
            expected_plan,
        };
        self.read.pending_defer_task = Some((request_id, request.clone()));
        ClientEffect::DeferTask {
            request_id,
            request,
        }
    }

    pub fn apply_defer_task_result<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        request_id: u64,
        result: Result<ServerSnapshot, ServerFailure>,
    ) -> ClientEffect {
        let Some((expected_request_id, request)) = self.read.pending_defer_task.take() else {
            return ClientEffect::None;
        };
        let task_id = request.task_id.clone();
        let invocation = ServerActionInvocation::DeferTask(request.clone());
        if expected_request_id != request_id {
            self.read.pending_defer_task = Some((expected_request_id, request));
            return ClientEffect::None;
        }
        match result {
            Ok(snapshot) => {
                self.record_server_success(invocation);
                self.read
                    .scheduled_rows
                    .retain(|row| row.task.task_id.as_deref() != Some(task_id.as_str()));
                if !self.finish_mutation_safety(storage, false) {
                    self.sessions.mutation_globally_blocked = true;
                }
                self.apply_mutation_snapshot_and_request_list(snapshot)
            }
            Err(error) => {
                let defer_plan_changed = matches!(
                    &error,
                    ServerFailure::Operation(WebError { code, .. })
                        if code == crate::web_error_codes::DEFER_PLAN_CHANGED
                );
                let selected_logical_date = request.selected_logical_date.clone();
                let keep_safety = keeps_safety_marker(&error);
                self.finish_failed_mutation(&task_id, invocation, error);
                if !self.finish_mutation_safety(storage, keep_safety) && !keep_safety {
                    self.sessions.mutation_globally_blocked = true;
                }
                if defer_plan_changed && !self.sessions.mutation_globally_blocked {
                    self.request_active_list(&selected_logical_date)
                } else {
                    ClientEffect::None
                }
            }
        }
    }

    pub fn apply_bootstrap_result(
        &mut self,
        request_id: u64,
        result: Result<ServerSnapshot, ServerFailure>,
    ) -> ClientEffect {
        if !consume_latest(&mut self.read.latest_bootstrap_request_id, request_id) {
            return ClientEffect::None;
        }
        match result {
            Ok(snapshot) => {
                let current_logical_date = snapshot.logical_date.clone();
                let selected_date = self.read.selected_logical_date.clone();
                if self.apply_snapshot_metadata(snapshot).is_none() {
                    return self.request_load_band();
                }
                self.record_server_success(ServerActionInvocation::Bootstrap);
                if let Some(logical_date) = selected_date {
                    return self.request_active_list(&logical_date);
                }
                if self.refresh_list_after_bootstrap {
                    self.refresh_list_after_bootstrap = false;
                    return self.request_active_list(&current_logical_date);
                }
                self.request_load_band()
            }
            Err(error) => {
                self.record_server_failure(ServerActionInvocation::Bootstrap, error);
                self.request_load_band()
            }
        }
    }

    pub fn apply_list_result(
        &mut self,
        request_id: u64,
        requested_date: &str,
        result: Result<WebSuccess<Vec<ScheduledTaskRow>>, ServerFailure>,
    ) -> ClientEffect {
        self.apply_list_result_with_policy(request_id, requested_date, result, false)
    }

    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    pub(crate) fn apply_background_list_result(
        &mut self,
        request_id: u64,
        requested_date: &str,
        result: Result<WebSuccess<Vec<ScheduledTaskRow>>, ServerFailure>,
    ) -> ClientEffect {
        self.apply_list_result_with_policy(request_id, requested_date, result, true)
    }

    fn apply_list_result_with_policy(
        &mut self,
        request_id: u64,
        requested_date: &str,
        result: Result<WebSuccess<Vec<ScheduledTaskRow>>, ServerFailure>,
        preserve_across_logical_date_change: bool,
    ) -> ClientEffect {
        let invocation = ServerActionInvocation::ListTasks(ListTasksRequest {
            logical_date: requested_date.to_owned(),
        });
        if self.read.list_mode != ListMode::Scheduled
            || !self.matches_requested_date(requested_date)
            || !consume_latest(&mut self.read.latest_list_request_id, request_id)
        {
            return ClientEffect::None;
        }
        let preserve_across_logical_date_change =
            self.read.requested_active_date.take().is_some() || preserve_across_logical_date_change;
        match result {
            Ok(success) => {
                let same_logical_date = self.read.snapshot.as_ref().is_some_and(|current| {
                    current.logical_date == success.snapshot.logical_date
                        && current.start_of_day_minutes == success.snapshot.start_of_day_minutes
                });
                let snapshot_result = if preserve_across_logical_date_change {
                    self.apply_snapshot_metadata(success.snapshot)
                } else {
                    self.apply_snapshot(success.snapshot)
                };
                if (preserve_across_logical_date_change && snapshot_result.is_some())
                    || snapshot_result == Some(false)
                    || (snapshot_result.is_none() && same_logical_date)
                {
                    self.read.selected_logical_date = Some(requested_date.to_owned());
                    self.read.scheduled_rows = success.data;
                    self.read.has_list = true;
                }
                if snapshot_result.is_some() {
                    self.record_server_success(invocation);
                }
            }
            Err(error) => self.record_server_failure(invocation, error),
        }
        self.request_invalidated_all_tasks_or_load_band()
    }

    pub fn apply_completed_list_result(
        &mut self,
        request_id: u64,
        requested_date: &str,
        result: Result<WebSuccess<CompletedTaskReport>, ServerFailure>,
    ) -> ClientEffect {
        self.apply_completed_list_result_with_policy(request_id, requested_date, result, false)
    }

    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    pub(crate) fn apply_background_completed_list_result(
        &mut self,
        request_id: u64,
        requested_date: &str,
        result: Result<WebSuccess<CompletedTaskReport>, ServerFailure>,
    ) -> ClientEffect {
        self.apply_completed_list_result_with_policy(request_id, requested_date, result, true)
    }

    fn apply_completed_list_result_with_policy(
        &mut self,
        request_id: u64,
        requested_date: &str,
        result: Result<WebSuccess<CompletedTaskReport>, ServerFailure>,
        preserve_across_logical_date_change: bool,
    ) -> ClientEffect {
        let invocation = ServerActionInvocation::ListCompletedTasks(ListCompletedTasksRequest {
            logical_date: requested_date.to_owned(),
        });
        if self.read.list_mode != ListMode::Completed
            || !self.matches_requested_date(requested_date)
            || !consume_latest(&mut self.read.latest_completed_list_request_id, request_id)
        {
            return ClientEffect::None;
        }
        let preserve_across_logical_date_change =
            self.read.requested_active_date.take().is_some() || preserve_across_logical_date_change;
        match result {
            Ok(success) => {
                let same_logical_date = self.read.snapshot.as_ref().is_some_and(|current| {
                    current.logical_date == success.snapshot.logical_date
                        && current.start_of_day_minutes == success.snapshot.start_of_day_minutes
                });
                let snapshot_result = if preserve_across_logical_date_change {
                    self.apply_snapshot_metadata(success.snapshot)
                } else {
                    self.apply_snapshot(success.snapshot)
                };
                if (preserve_across_logical_date_change && snapshot_result.is_some())
                    || snapshot_result == Some(false)
                    || (snapshot_result.is_none() && same_logical_date)
                {
                    self.read.selected_logical_date = Some(requested_date.to_owned());
                    self.read.completed_report = Some((requested_date.to_owned(), success.data));
                    self.read.has_list = true;
                }
                if snapshot_result.is_some() {
                    self.record_server_success(invocation);
                }
            }
            Err(error) => self.record_server_failure(invocation, error),
        }
        self.request_load_band()
    }

    fn matches_requested_date(&self, date: &str) -> bool {
        self.read
            .requested_active_date
            .as_deref()
            .is_none_or(|expected| expected == date)
    }

    pub fn apply_auto_session_result<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        request_id: u64,
        result: Result<WebSuccess<Option<SessionTask>>, ServerFailure>,
    ) -> ClientEffect {
        if !consume_latest(&mut self.read.latest_auto_request_id, request_id) {
            return ClientEffect::None;
        }
        self.read.auto_session_in_flight = false;
        match result {
            Ok(success) => {
                let _ = self.apply_snapshot(success.snapshot);
                self.read.auto_session_empty = success.data.is_none();
                self.record_server_success(ServerActionInvocation::AutoSession);
                if let Some(task) = success.data {
                    self.add_session(storage, &task);
                }
            }
            Err(error) => self.record_server_failure(ServerActionInvocation::AutoSession, error),
        }
        self.request_load_band()
    }

    pub(super) fn apply_snapshot(&mut self, snapshot: ServerSnapshot) -> Option<bool> {
        let changed = self.apply_snapshot_metadata(snapshot)?;
        if changed {
            self.read.selected_logical_date = None;
            self.read.scheduled_rows.clear();
            self.read.completed_report = None;
            self.read.has_list = false;
        }
        Some(changed)
    }

    pub(super) fn apply_mutation_snapshot_and_request_list(
        &mut self,
        snapshot: ServerSnapshot,
    ) -> ClientEffect {
        self.invalidate_task_caches();
        let _ = self.apply_snapshot_metadata(snapshot);
        self.request_selected_or_current_list()
    }

    pub(super) fn request_selected_or_current_list(&mut self) -> ClientEffect {
        let logical_date = self.read.selected_logical_date.clone().or_else(|| {
            self.read
                .snapshot
                .as_ref()
                .map(|snapshot| snapshot.logical_date.clone())
        });
        logical_date.map_or(ClientEffect::None, |date| self.request_active_list(&date))
    }

    pub(super) fn apply_snapshot_metadata(&mut self, snapshot: ServerSnapshot) -> Option<bool> {
        if snapshot.start_of_day_minutes >= 1440 {
            return None;
        }
        if self
            .read
            .snapshot
            .as_ref()
            .is_some_and(|current| current.observed_at_epoch_ms > snapshot.observed_at_epoch_ms)
        {
            return None;
        }
        let boundary_changed =
            self.read.snapshot.as_ref().is_some_and(|current| {
                current.start_of_day_minutes != snapshot.start_of_day_minutes
            });
        let changed = self
            .read
            .snapshot
            .as_ref()
            .is_none_or(|current| current.logical_date != snapshot.logical_date)
            || boundary_changed;
        if boundary_changed {
            self.read.latest_list_request_id = None;
            self.read.latest_completed_list_request_id = None;
            self.read.scheduled_rows.clear();
            self.read.completed_report = None;
            self.read.has_list = false;
            self.invalidate_all_tasks();
            self.invalidate_load_cache();
        }
        if changed {
            self.read.date_buttons =
                logical_date_buttons_for_mode(&snapshot.logical_date, self.read.list_mode)
                    .unwrap_or_default();
            self.normalize_stale_in_progress_summary(&snapshot.logical_date);
        }
        self.read.snapshot = Some(snapshot);
        Some(changed)
    }

    fn normalize_stale_in_progress_summary(&mut self, current_logical_date: &str) {
        let active = self.has_completed_list();
        let Some((date, report)) = self.read.completed_report.as_mut() else {
            return;
        };
        if date == current_logical_date {
            return;
        };
        let Some(in_progress) = report.in_progress_actual_work_seconds else {
            return;
        };
        let Some(completed_total) = report.total_actual_work_seconds.checked_sub(in_progress)
        else {
            self.read.completed_report = None;
            self.read.has_list &= !active;
            return;
        };
        let recorded_percentage = if report.available_seconds == 0 {
            Some(None)
        } else {
            let total = i128::from(completed_total);
            let available = i128::from(report.available_seconds);
            i64::try_from((total * 100 + available / 2) / available)
                .ok()
                .map(Some)
        };
        let Some(recorded_percentage) = recorded_percentage else {
            self.read.completed_report = None;
            self.read.has_list &= !active;
            return;
        };
        report.in_progress_actual_work_seconds = None;
        report.total_actual_work_seconds = completed_total;
        report.recorded_percentage = recorded_percentage;
    }

    pub(super) fn allocate_read_request_id(&mut self) -> Option<u64> {
        let request_id = self.read.next_request_id;
        self.read.next_request_id = request_id.checked_add(1)?;
        Some(request_id)
    }
}

fn consume_latest(latest_request_id: &mut Option<u64>, request_id: u64) -> bool {
    if *latest_request_id != Some(request_id) {
        return false;
    }
    *latest_request_id = None;
    true
}
