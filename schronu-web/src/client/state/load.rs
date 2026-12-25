use super::*;
use crate::client::rho_activity::RhoActivity;
use crate::{BandDay, ListCompletedTasksRequest, LoadData, RoutineLoadReport, WebSuccess};
use chrono::{Duration, NaiveDate};
use schronu_shared::rho::RhoHistory;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RhoViewState {
    pub(crate) day: NaiveDate,
    pub(crate) last_date: NaiveDate,
    pub(crate) report: Option<RhoHistory>,
    pub(crate) activity: RhoActivity,
    pub(crate) loading: bool,
    pub(crate) error: Option<String>,
}

pub(super) struct LoadState {
    pub(super) rows: Vec<BandDay>,
    pub(super) repetition_skip_sources: Vec<crate::RepetitionSkipSource>,
    pub(super) routine_load_report: Option<RoutineLoadReport>,
    pub(super) observed_at_epoch_ms: Option<i64>,
    pub(super) loading: bool,
    pub(super) error: Option<String>,
    pub(super) latest_request_id: Option<u64>,
    rho_request: Option<(u64, NaiveDate)>,
    rho_report: Option<(NaiveDate, RhoHistory)>,
    rho_error: Option<(NaiveDate, String)>,
}

impl LoadState {
    pub(super) fn new() -> Self {
        Self {
            rows: Vec::new(),
            repetition_skip_sources: Vec::new(),
            routine_load_report: None,
            observed_at_epoch_ms: None,
            loading: false,
            error: None,
            latest_request_id: None,
            rho_request: None,
            rho_report: None,
            rho_error: None,
        }
    }
}

impl ClientState {
    pub fn repetition_skip_sources(&self) -> &[crate::RepetitionSkipSource] {
        &self.load.repetition_skip_sources
    }

    pub fn band_rows(&self) -> &[BandDay] {
        &self.load.rows
    }

    pub fn band_observed_at_epoch_ms(&self) -> Option<i64> {
        self.load.observed_at_epoch_ms
    }

    pub fn routine_load_report(&self) -> Option<&RoutineLoadReport> {
        self.load.routine_load_report.as_ref()
    }

    pub fn band_loading(&self) -> bool {
        self.load.loading
    }

    pub fn band_error(&self) -> Option<&str> {
        self.load.error.as_deref()
    }

    pub(super) fn invalidate_load_cache(&mut self) {
        self.load = LoadState::new();
    }

    pub(super) fn invalidate_load_requests(&mut self) {
        self.load.latest_request_id = None;
        self.load.loading = false;
        self.load.rho_request = None;
    }

    fn rho_dates(&self) -> Option<(NaiveDate, NaiveDate)> {
        let today: NaiveDate = self.snapshot()?.logical_date.parse().ok()?;
        let day = self
            .selected_logical_date()
            .and_then(|date| date.parse().ok())
            .unwrap_or(today);
        let last_date = today
            .checked_add_signed(Duration::days(27))
            .unwrap_or(NaiveDate::MAX);
        Some((day, last_date))
    }

    #[cfg_attr(
        not(any(
            all(test, feature = "server"),
            all(feature = "web", target_arch = "wasm32")
        )),
        allow(dead_code)
    )]
    pub(crate) fn rho_view(&self) -> Option<RhoViewState> {
        let (day, last_date) = self.rho_dates()?;
        Some(RhoViewState {
            day,
            last_date,
            activity: RhoActivity {
                sessions: self
                    .sessions()
                    .iter()
                    .map(|session| {
                        let end = self
                            .session_stopped_at_epoch_ms(&session.task_id)
                            .unwrap_or(self.tick_now_epoch_ms());
                        (session.clone(), end.div_euclid(1000))
                    })
                    .collect(),
                recorded: Vec::new(),
                completed_tasks: Default::default(),
            },
            report: self
                .load
                .rho_report
                .as_ref()
                .filter(|(date, _)| *date == day && day <= last_date)
                .map(|(_, report)| report.clone()),
            loading: self.load.rho_request.is_some_and(|(_, date)| date == day),
            error: self
                .load
                .rho_error
                .as_ref()
                .filter(|(date, _)| *date == day && day <= last_date)
                .map(|(_, error)| error.clone()),
        })
    }

    fn request_rho_history(&mut self) -> ClientEffect {
        let Some((day, last_date)) = self.rho_dates() else {
            return ClientEffect::None;
        };
        if day > last_date {
            return ClientEffect::None;
        }
        let Some(request_id) = self.allocate_read_request_id() else {
            return ClientEffect::None;
        };
        self.load.rho_request = Some((request_id, day));
        self.load.rho_error = None;
        ClientEffect::RhoHistory {
            request_id,
            request: ListCompletedTasksRequest {
                logical_date: day.to_string(),
            },
        }
    }

    #[cfg(any(
        all(test, any(feature = "web", feature = "server")),
        all(feature = "web", target_arch = "wasm32")
    ))]
    pub(crate) fn apply_rho_history_result(
        &mut self,
        request_id: u64,
        result: Result<RhoHistory, ServerFailure>,
    ) {
        let Some((expected_id, day)) = self.load.rho_request else {
            return;
        };
        if request_id != expected_id {
            return;
        }
        self.load.rho_request = None;
        if !self
            .rho_dates()
            .is_some_and(|(selected, _)| day == selected)
        {
            return;
        }
        match result {
            Ok(report) => self.load.rho_report = Some((day, report)),
            Err(error) => {
                let message = match error {
                    ServerFailure::Operation(error) => error.message,
                    ServerFailure::Transport(_) => {
                        "ρ推移を取得できませんでした。再試行してください。".to_owned()
                    }
                };
                self.load.rho_error = Some((day, message));
            }
        }
    }

    pub fn request_load_band(&mut self) -> ClientEffect {
        self.invalidate_load_requests();
        let Some(request_id) = self.allocate_read_request_id() else {
            return ClientEffect::None;
        };
        self.load.latest_request_id = Some(request_id);
        self.load.loading = true;
        self.load.error = None;
        ClientEffect::LoadBand { request_id }
    }

    pub fn apply_load_band_result(
        &mut self,
        request_id: u64,
        result: Result<WebSuccess<LoadData>, ServerFailure>,
    ) -> ClientEffect {
        let invocation = ServerActionInvocation::LoadBand;
        if self.load.latest_request_id != Some(request_id) {
            return ClientEffect::None;
        }
        self.load.latest_request_id = None;
        self.load.loading = false;
        match result {
            Ok(success) => {
                let observed_at = success.snapshot.observed_at_epoch_ms;
                let boundary_changed = self.snapshot().is_some_and(|current| {
                    current.start_of_day_minutes != success.snapshot.start_of_day_minutes
                });
                if self.apply_snapshot_metadata(success.snapshot).is_none() {
                    return self.request_rho_history();
                }
                self.load.repetition_skip_sources = success.data.repetition_skip_sources;
                self.load.rows = success.data.band_days;
                self.load.routine_load_report = Some(success.data.routine_load);
                self.load.observed_at_epoch_ms = Some(observed_at);
                self.load.error = None;
                self.record_server_success(invocation);
                if boundary_changed {
                    let effect = self.request_selected_or_current_list();
                    if effect != ClientEffect::None {
                        return effect;
                    }
                }
            }
            Err(error) => {
                self.load.error = Some(match &error {
                    ServerFailure::Operation(error) => error.message.clone(),
                    ServerFailure::Transport(_) => {
                        "負荷を取得できませんでした。再試行してください。".to_owned()
                    }
                });
                if self.diagnostics.display_error.as_ref().is_none_or(|error| {
                    matches!(
                        error,
                        DisplayError::Operation {
                            operation: Operation::LoadBand,
                            ..
                        } | DisplayError::Transport {
                            operation: Operation::LoadBand,
                            ..
                        }
                    )
                }) {
                    self.record_server_failure(invocation, error);
                }
            }
        }
        self.request_rho_history()
    }
}
