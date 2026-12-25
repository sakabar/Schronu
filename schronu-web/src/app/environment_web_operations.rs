use crate::{
    web_error_codes, AllTaskPage, AllTaskRow, BandDay, BandDurations, CompleteSessionRequest,
    CompleteSessionResponse, CompletedTaskReport, CompletedTaskRow, CreateTaskRequest,
    CreateTaskResult, DeadlineDisplayKind, DeferMode, DeferPlan, DeferTaskRequest,
    ListAllTasksRequest, ListCompletedTasksRequest, ListTasksRequest, LoadData, OfflineBundle,
    OfflineOperation, OfflineOperationKind, RecordSessionRequest, RecordSessionResult, RetryAdvice,
    RoutineLoadReport, RoutineLoadRow, ScheduleOccurrence, ScheduledTask, ScheduledTaskRow,
    ServerSnapshot, SessionTask, TaskCreationDay, TaskDisplayKind, WebError, WebOperations,
    WebSuccess, WebWorkerHandle,
};
use chrono::{DateTime, Local, NaiveDate};
use schronu::adapter::controller::{
    resolve_project_storage_directory, AllTaskPageDto, AllTaskRowDto, BandDayDto,
    CompleteSessionRequest as CoreCompleteSessionRequest, CompletedTaskReportDto,
    CompletedTaskRowDto, DeadlineDisplayKind as CoreDeadlineDisplayKind, DeferModeDto,
    DeferPlanRequest as CoreDeferPlanRequest, DeferTaskRequest as CoreDeferTaskRequest,
    LoadDataDto, OfflineOperationDto, OfflineOperationKind as CoreOfflineOperationKind,
    RecordSessionRequest as CoreRecordSessionRequest, RoutineLoadReportDto, RoutineLoadRowDto,
    ScheduleOccurrenceDto, ScheduledTaskDto, ScheduledTaskRowDto,
    ServerSnapshot as CoreServerSnapshot, SessionTaskDto, TaskDisplayKind as CoreTaskDisplayKind,
    WebService, WebSuccess as CoreWebSuccess,
};
use schronu::adapter::gateway::schronu_config::load_schronu_config;
use schronu::application::task_use_case::{
    DeferMode as CoreDeferMode, TaskCreationDay as CoreTaskCreationDay,
};
use schronu_shared::rho::RhoHistory;
use std::env;
use std::ffi::OsString;
use uuid::Uuid;

trait Clock: 'static {
    fn now(&mut self) -> DateTime<Local>;
}

struct SystemClock;

impl Clock for SystemClock {
    fn now(&mut self) -> DateTime<Local> {
        Local::now()
    }
}

pub fn web_worker_from_environment() -> WebWorkerHandle {
    WebWorkerHandle::spawn(EnvironmentWebOperations::new)
}

struct EnvironmentWebOperations<C = SystemClock> {
    config_path: Option<OsString>,
    storage_directory: Option<OsString>,
    clock: C,
    service: Option<WebService>,
}

impl EnvironmentWebOperations<SystemClock> {
    fn new() -> Self {
        Self::with_environment_and_clock(
            env::var_os("SCHRONU_CONFIG_PATH"),
            env::var_os("SCHRONU_STORAGE_DIR"),
            SystemClock,
        )
    }
}

impl<C: Clock> EnvironmentWebOperations<C> {
    fn with_environment_and_clock(
        config_path: Option<OsString>,
        storage_directory: Option<OsString>,
        clock: C,
    ) -> Self {
        Self {
            config_path,
            storage_directory,
            clock,
            service: None,
        }
    }

    fn service(&mut self) -> Result<&mut WebService, WebError> {
        if self.service.is_none() {
            let config =
                load_schronu_config(self.config_path.clone()).map_err(|_| configuration_error())?;
            let directory = resolve_project_storage_directory(self.storage_directory.clone())
                .map_err(|_| configuration_error())?;
            self.service = Some(WebService::new(directory, config));
        }
        self.service.as_mut().ok_or_else(configuration_error)
    }
}

impl<C: Clock> WebOperations for EnvironmentWebOperations<C> {
    fn prepare_offline(&mut self, active_task_ids: Vec<String>) -> Result<OfflineBundle, WebError> {
        let now = self.clock.now();
        let active_task_ids: Vec<_> = active_task_ids
            .iter()
            .filter_map(|id| Uuid::parse_str(id).ok())
            .collect();
        let bundle = self.service()?.prepare_offline_at(now, &active_task_ids)?;
        Ok(OfflineBundle {
            rho_days: bundle.rho_days,
            snapshot: bundle.snapshot.into(),
            buffer_work_seconds_by_task: bundle.buffer_work_seconds_by_task,
            days: bundle
                .days
                .into_iter()
                .map(|(day, rows)| (day, rows.convert()))
                .collect(),
            load: bundle.load.convert(),
            splittable_task_ids: bundle.splittable_task_ids,
            project_names: bundle.project_names,
            task_links: bundle.task_links,
            obsidian_search_uris: bundle.obsidian_search_uris,
            handoff_children: bundle.handoff_children,
        })
    }

    fn sync_offline_operation(&mut self, request: OfflineOperation) -> Result<(), WebError> {
        let uuid = |value: &str| {
            Uuid::parse_str(value).map_err(|_| WebError {
                message: "操作IDとタスクIDはUUID形式で指定してください。".to_owned(),
                ..invalid_input_error()
            })
        };
        let request = OfflineOperationDto {
            operation_id: uuid(&request.operation_id)?,
            task_id: uuid(&request.task_id)?,
            kind: match request.kind {
                OfflineOperationKind::Record => CoreOfflineOperationKind::Record,
                OfflineOperationKind::Split => CoreOfflineOperationKind::Split,
                OfflineOperationKind::Complete => CoreOfflineOperationKind::Complete,
                OfflineOperationKind::CompleteWithoutRecording => {
                    CoreOfflineOperationKind::CompleteWithoutRecording
                }
            },
            started_at_epoch_ms: request.started_at_epoch_ms,
            ended_at_epoch_ms: request.ended_at_epoch_ms,
            expected_actual_work_seconds: request.expected_actual_work_seconds,
            expected_estimated_work_seconds: request.expected_estimated_work_seconds,
        };
        let now = self.clock.now();
        self.service()?
            .sync_offline_operation_at(now, request)
            .map_err(Into::into)
    }
    fn create_task(
        &mut self,
        request: CreateTaskRequest,
    ) -> Result<WebSuccess<CreateTaskResult>, WebError> {
        let operation_now = self.clock.now();
        let (snapshot, task_id, pending_until_epoch_ms) = self
            .service()?
            .create_task_at(
                operation_now,
                request.name,
                request.estimated_work_minutes,
                match request.creation_day {
                    TaskCreationDay::Today => CoreTaskCreationDay::Today,
                    TaskCreationDay::SevenDaysLater => CoreTaskCreationDay::SevenDaysLater,
                },
            )
            .map_err(WebError::from)?;
        Ok(WebSuccess {
            snapshot: snapshot.into(),
            data: CreateTaskResult {
                task_id,
                pending_until_epoch_ms,
            },
        })
    }

    fn bootstrap(&mut self) -> Result<ServerSnapshot, WebError> {
        let operation_now = self.clock.now();
        self.service()?
            .bootstrap_at(operation_now)
            .map(Into::into)
            .map_err(Into::into)
    }

    fn resolve_obsidian_search_uri(&mut self, task_id: String) -> Result<String, WebError> {
        let task_id = Uuid::parse_str(&task_id).map_err(|_| WebError {
            message: "task_idはUUID形式で指定してください。".to_owned(),
            ..invalid_input_error()
        })?;
        let operation_now = self.clock.now();
        self.service()?
            .resolve_obsidian_search_uri_at(operation_now, task_id)
            .map_err(Into::into)
    }

    fn resolve_task_link(&mut self, task_id: String) -> Result<Option<String>, WebError> {
        let task_id = Uuid::parse_str(&task_id).map_err(|_| invalid_input_error())?;
        let operation_now = self.clock.now();
        self.service()?
            .resolve_task_link_at(operation_now, task_id)
            .map_err(Into::into)
    }

    fn list_tasks(
        &mut self,
        request: ListTasksRequest,
    ) -> Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError> {
        let operation_now = self.clock.now();
        let logical_date = NaiveDate::parse_from_str(&request.logical_date, "%Y-%m-%d")
            .map_err(|_| invalid_input_error())?;
        self.service()?
            .list_tasks_at(operation_now, logical_date)
            .map(convert_success)
            .map_err(Into::into)
    }

    fn list_completed_tasks(
        &mut self,
        request: ListCompletedTasksRequest,
    ) -> Result<WebSuccess<CompletedTaskReport>, WebError> {
        let operation_now = self.clock.now();
        let logical_date = parse_strict_logical_date(&request.logical_date)?;
        self.service()?
            .list_completed_tasks_at(operation_now, logical_date)
            .map(convert_success)
            .map_err(Into::into)
    }

    fn rho_history(&mut self, request: ListCompletedTasksRequest) -> Result<RhoHistory, WebError> {
        let logical_date = parse_strict_logical_date(&request.logical_date)?;
        let operation_now = self.clock.now();
        self.service()?
            .rho_history_at(operation_now, logical_date)
            .map_err(Into::into)
    }

    fn list_all_tasks(
        &mut self,
        request: ListAllTasksRequest,
    ) -> Result<WebSuccess<AllTaskPage>, WebError> {
        let operation_now = self.clock.now();
        self.service()?
            .list_all_tasks_at(operation_now, request.cursor)
            .map(convert_success)
            .map_err(Into::into)
    }

    fn load_band(&mut self) -> Result<WebSuccess<LoadData>, WebError> {
        let operation_now = self.clock.now();
        self.service()?
            .load_band_at(operation_now)
            .map(convert_success)
            .map_err(Into::into)
    }

    fn auto_session(
        &mut self,
        max_minutes: Option<i64>,
    ) -> Result<WebSuccess<Option<SessionTask>>, WebError> {
        let operation_now = self.clock.now();
        self.service()?
            .auto_session_at_with_minutes(operation_now, max_minutes)
            .map(convert_success)
            .map_err(Into::into)
    }

    fn set_repetition_skip(
        &mut self,
        request: crate::RepetitionSkipRequest,
    ) -> Result<ServerSnapshot, WebError> {
        let source = Uuid::parse_str(&request.source_task_id).map_err(|_| invalid_input_error())?;
        let datetime = |ms| {
            DateTime::from_timestamp_millis(ms)
                .map(|value| value.with_timezone(&Local))
                .ok_or_else(invalid_input_error)
        };
        let deadline = request.deadline_epoch_ms.map(datetime).transpose()?;
        let expected = request
            .expected_first_deadline_epoch_ms
            .map(datetime)
            .transpose()?;
        let now = self.clock.now();
        self.service()?
            .set_repetition_skip_at(
                now,
                source,
                deadline,
                expected,
                request.expected_generation_token,
                request.skipped,
            )
            .map(Into::into)
            .map_err(Into::into)
    }

    fn defer_task(&mut self, request: DeferTaskRequest) -> Result<ServerSnapshot, WebError> {
        let operation_now = self.clock.now();
        self.service()?
            .defer_task_at(operation_now, request.into())
            .map(Into::into)
            .map_err(Into::into)
    }

    fn record_session(
        &mut self,
        request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebError> {
        let operation_now = self.clock.now();
        self.service()?
            .record_session_at(operation_now, request.into())
            .map(convert_success)
            .map_err(Into::into)
    }

    fn complete_work_slice(
        &mut self,
        request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebError> {
        let operation_now = self.clock.now();
        self.service()?
            .complete_work_slice_at(operation_now, request.into())
            .map(convert_success)
            .map_err(Into::into)
    }

    fn complete_session(
        &mut self,
        request: CompleteSessionRequest,
    ) -> Result<CompleteSessionResponse, WebError> {
        let operation_now = self.clock.now();
        self.service()?
            .complete_session_at(operation_now, request.into())
            .map(convert_success)
            .map_err(Into::into)
    }
}

fn parse_strict_logical_date(value: &str) -> Result<NaiveDate, WebError> {
    let logical_date =
        NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| invalid_input_error())?;
    if logical_date.format("%Y-%m-%d").to_string() != value {
        return Err(invalid_input_error());
    }
    Ok(logical_date)
}

impl From<CoreServerSnapshot> for ServerSnapshot {
    fn from(snapshot: CoreServerSnapshot) -> Self {
        Self {
            start_of_day_minutes: snapshot.start_of_day_minutes,
            observed_at_epoch_ms: snapshot.observed_at_epoch_ms,
            logical_date: snapshot.logical_date,
            buffer_seconds: snapshot.buffer_seconds,
        }
    }
}

impl From<SessionTaskDto> for SessionTask {
    fn from(task: SessionTaskDto) -> Self {
        Self {
            start_time_epoch_ms: task.start_time_epoch_ms,
            pending_until_epoch_ms: task.pending_until_epoch_ms,
            task_id: task.task_id,
            task_name: task.task_name,
            estimated_work_seconds: task.estimated_work_seconds,
            actual_work_seconds: task.actual_work_seconds,
            estimate_success_percentage: task.estimate_success_percentage,
        }
    }
}

impl From<ScheduledTaskDto> for ScheduledTask {
    fn from(task: ScheduledTaskDto) -> Self {
        Self {
            duration_stddev_seconds: task.duration_stddev_seconds,
            pending_until_epoch_ms: task.pending_until_epoch_ms,
            start_time_epoch_ms: task.start_time_epoch_ms,
            task_id: task.task_id,
            task_name: task.task_name,
            estimated_work_seconds: task.estimated_work_seconds,
            actual_work_seconds: task.actual_work_seconds,
            estimate_success_percentage: task.estimate_success_percentage,
        }
    }
}

impl From<ScheduleOccurrenceDto> for ScheduleOccurrence {
    fn from(occurrence: ScheduleOccurrenceDto) -> Self {
        match occurrence {
            ScheduleOccurrenceDto::Actual { task_id } => Self::Actual { task_id },
            ScheduleOccurrenceDto::Projected {
                occurrence_key,
                source_task_id,
            } => Self::Projected {
                occurrence_key,
                source_task_id,
            },
            ScheduleOccurrenceDto::LegacyActual => Self::LegacyActual,
        }
    }
}

impl From<CoreTaskDisplayKind> for TaskDisplayKind {
    fn from(kind: CoreTaskDisplayKind) -> Self {
        match kind {
            CoreTaskDisplayKind::Fixed => Self::Fixed,
            CoreTaskDisplayKind::Repetitive => Self::Repetitive,
            CoreTaskDisplayKind::NonRepetitive => Self::NonRepetitive,
        }
    }
}

impl From<CoreDeadlineDisplayKind> for DeadlineDisplayKind {
    fn from(kind: CoreDeadlineDisplayKind) -> Self {
        match kind {
            CoreDeadlineDisplayKind::None => Self::None,
            CoreDeadlineDisplayKind::Overrun => Self::Overrun,
            CoreDeadlineDisplayKind::Today => Self::Today,
            CoreDeadlineDisplayKind::Future => Self::Future,
        }
    }
}

impl From<ScheduledTaskRowDto> for ScheduledTaskRow {
    fn from(row: ScheduledTaskRowDto) -> Self {
        Self {
            task: row.task.into(),
            display_task_name: Some(row.display_task_name),
            advanceable_days: row.advanceable_days,
            occurrence: row.occurrence.into(),
            schedule_start_epoch_ms: row.schedule_start_epoch_ms,
            schedule_end_epoch_ms: row.schedule_end_epoch_ms,
            deadline_epoch_ms: row.deadline_epoch_ms,
            deadline_label: row.deadline_label,
            misses_deadline: row.misses_deadline,
            task_display_kind: row.task_display_kind.into(),
            deadline_display_kind: row.deadline_display_kind.into(),
            is_leaf: row.is_leaf,
            defer_plan: row.defer_plan.map(|plan| DeferPlan {
                mode: match plan.mode {
                    DeferModeDto::Normal => DeferMode::Normal,
                    DeferModeDto::DeadlineLimited => DeferMode::DeadlineLimited,
                    DeferModeDto::RoutinePeriod => DeferMode::RoutinePeriod,
                },
                requested_pending_until_epoch_ms: plan.requested_pending_until_epoch_ms,
                effective_pending_until_epoch_ms: plan.effective_pending_until_epoch_ms,
                repetition_interval_days: plan.repetition_interval_days,
            }),
        }
    }
}

impl From<AllTaskRowDto> for AllTaskRow {
    fn from(row: AllTaskRowDto) -> Self {
        Self {
            task: row.task.into(),
            display_task_name: Some(row.display_task_name),
            advanceable_days: row.advanceable_days,
            occurrence: row.occurrence.into(),
            segment_index: row.segment_index,
            schedule_date: row.schedule_date,
            deadline_epoch_ms: row.deadline_epoch_ms,
            deadline_label: row.deadline_label,
            misses_deadline: row.misses_deadline,
            task_display_kind: row.task_display_kind.into(),
            deadline_display_kind: row.deadline_display_kind.into(),
            is_leaf: row.is_leaf,
        }
    }
}

impl From<CompletedTaskRowDto> for CompletedTaskRow {
    fn from(row: CompletedTaskRowDto) -> Self {
        Self {
            task_id: row.task_id,
            task_name: row.task_name,
            project_name: row.project_name,
            completed_at_epoch_ms: row.completed_at_epoch_ms,
            actual_work_seconds: row.actual_work_seconds,
            estimated_work_seconds: row.estimated_work_seconds,
            task_display_kind: row.task_display_kind.into(),
        }
    }
}

impl From<CompletedTaskReportDto> for CompletedTaskReport {
    fn from(report: CompletedTaskReportDto) -> Self {
        Self {
            rows: report.rows.into_iter().map(Into::into).collect(),
            in_progress_actual_work_seconds: report.in_progress_actual_work_seconds,
            total_actual_work_seconds: report.total_actual_work_seconds,
            available_seconds: report.available_seconds,
            recorded_percentage: report.recorded_percentage,
        }
    }
}

impl From<BandDayDto> for BandDay {
    fn from(day: BandDayDto) -> Self {
        Self {
            logical_date: day.logical_date.format("%Y-%m-%d").to_string(),
            accumulated_rho_diff_seconds: day.accumulated_rho_diff_seconds,
            accumulated_free_diff_seconds: day.accumulated_free_diff_seconds,
            durations: BandDurations {
                unavailable_seconds: day.durations.unavailable_seconds,
                elapsed_seconds: day.durations.elapsed_seconds,
                repetitive_seconds: day.durations.repetitive_seconds,
                non_repetitive_seconds: day.durations.non_repetitive_seconds,
                rho_leeway_seconds: day.durations.rho_leeway_seconds,
            },
        }
    }
}

impl From<RoutineLoadRowDto> for RoutineLoadRow {
    fn from(row: RoutineLoadRowDto) -> Self {
        Self {
            project_task_id: row.project_task_id,
            project_name: row.project_name,
            routine_task_id: row.routine_task_id,
            routine_name: row.routine_name,
            repetition_interval_days: row.repetition_interval_days,
            total_work_seconds: row.total_work_seconds,
            occurrence_day_count: row.occurrence_day_count,
            average_work_seconds: Some(row.average_work_seconds),
            peak_date: row.peak_date.format("%Y-%m-%d").to_string(),
            peak_work_seconds: row.peak_work_seconds,
            duration_stddev_seconds: row.duration_stddev_seconds,
            historical_mean_difference_seconds_by_date: row
                .historical_mean_difference_seconds_by_date
                .into_iter()
                .map(|(date, seconds)| (date.format("%Y-%m-%d").to_string(), seconds))
                .collect(),
            work_seconds_by_date: row
                .work_seconds_by_date
                .into_iter()
                .map(|(date, seconds)| (date.format("%Y-%m-%d").to_string(), seconds))
                .collect(),
        }
    }
}

impl From<RoutineLoadReportDto> for RoutineLoadReport {
    fn from(report: RoutineLoadReportDto) -> Self {
        Self {
            start_date: report.start_date.format("%Y-%m-%d").to_string(),
            end_date: report.end_date.format("%Y-%m-%d").to_string(),
            horizon_day_count: report.horizon_day_count,
            full_day_available_seconds_by_date: report
                .full_day_available_seconds_by_date
                .into_iter()
                .map(|(date, seconds)| (date.format("%Y-%m-%d").to_string(), seconds))
                .collect(),
            forecast_by_date: report
                .forecast_by_date
                .into_iter()
                .map(|(date, forecast)| {
                    (
                        date.to_string(),
                        crate::wire::RoutineLoadForecast {
                            mean_remaining_seconds: forecast.mean_remaining_seconds,
                            variance_seconds_squared: forecast.variance_seconds_squared,
                            estimated_occurrence_count: forecast.estimated_occurrence_count,
                        },
                    )
                })
                .collect(),
            rows: report.rows.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<RecordSessionRequest> for CoreRecordSessionRequest {
    fn from(request: RecordSessionRequest) -> Self {
        Self {
            task_id: request.task_id,
            started_at_epoch_ms: request.started_at_epoch_ms,
            ended_at_epoch_ms: request.ended_at_epoch_ms,
            expected_actual_work_seconds: request.expected_actual_work_seconds,
        }
    }
}

impl From<DeferTaskRequest> for CoreDeferTaskRequest {
    fn from(request: DeferTaskRequest) -> Self {
        Self {
            task_id: request.task_id,
            selected_logical_date: request.selected_logical_date,
            expected_plan: CoreDeferPlanRequest {
                mode: match request.expected_plan.mode {
                    DeferMode::Normal => CoreDeferMode::Normal,
                    DeferMode::DeadlineLimited => CoreDeferMode::DeadlineLimited,
                    DeferMode::RoutinePeriod => CoreDeferMode::RoutinePeriod,
                },
                requested_pending_until_epoch_ms: request
                    .expected_plan
                    .requested_pending_until_epoch_ms,
                effective_pending_until_epoch_ms: request
                    .expected_plan
                    .effective_pending_until_epoch_ms,
                repetition_interval_days: request.expected_plan.repetition_interval_days,
            },
        }
    }
}

impl From<CompleteSessionRequest> for CoreCompleteSessionRequest {
    fn from(request: CompleteSessionRequest) -> Self {
        Self {
            task_id: request.task_id,
            started_at_epoch_ms: request.started_at_epoch_ms,
            ended_at_epoch_ms: request.ended_at_epoch_ms,
            expected_actual_work_seconds: request.expected_actual_work_seconds,
            record_elapsed_seconds: request.record_elapsed_seconds,
        }
    }
}

trait ConvertData {
    type Output;
    fn convert(self) -> Self::Output;
}

impl ConvertData for Vec<ScheduledTaskRowDto> {
    type Output = Vec<ScheduledTaskRow>;

    fn convert(self) -> Self::Output {
        self.into_iter().map(Into::into).collect()
    }
}

impl ConvertData for CompletedTaskReportDto {
    type Output = CompletedTaskReport;

    fn convert(self) -> Self::Output {
        self.into()
    }
}

impl ConvertData for LoadDataDto {
    type Output = LoadData;

    fn convert(self) -> Self::Output {
        LoadData {
            repetition_skip_sources: self
                .repetition_skip_sources
                .into_iter()
                .map(|source| crate::RepetitionSkipSource {
                    source_task_id: source.source_task_id,
                    source_name: source.source_name,
                    generation_token: source.generation_token,
                    completion_anchor: source.completion_anchor,
                    skipped_deadline_epoch_ms: source.skipped_deadline_epoch_ms,
                    skip_next_occurrence: source.skip_next_occurrence,
                    first_projected_deadline_epoch_ms: source.first_projected_deadline_epoch_ms,
                })
                .collect(),
            band_days: self.band_days.into_iter().map(Into::into).collect(),
            routine_load: self.routine_load.into(),
        }
    }
}

impl ConvertData for AllTaskPageDto {
    type Output = AllTaskPage;

    fn convert(self) -> Self::Output {
        AllTaskPage {
            rows: self.rows.into_iter().map(Into::into).collect(),
            next_cursor: self.next_cursor,
        }
    }
}

impl ConvertData for Option<SessionTaskDto> {
    type Output = Option<SessionTask>;

    fn convert(self) -> Self::Output {
        self.map(Into::into)
    }
}

impl ConvertData for schronu::adapter::controller::RecordSessionResult {
    type Output = RecordSessionResult;

    fn convert(self) -> Self::Output {
        RecordSessionResult {
            actual_work_seconds: self.actual_work_seconds,
        }
    }
}

fn convert_success<T: ConvertData>(success: CoreWebSuccess<T>) -> WebSuccess<T::Output> {
    WebSuccess {
        snapshot: success.snapshot.into(),
        data: success.data.convert(),
    }
}

fn invalid_input_error() -> WebError {
    WebError {
        code: web_error_codes::INVALID_INPUT.to_owned(),
        message: "logical_dateはYYYY-MM-DD形式で指定してください。".to_owned(),
        retry_advice: RetryAdvice::ManualCheck,
        current_actual_work_seconds: None,
    }
}

fn configuration_error() -> WebError {
    WebError {
        code: web_error_codes::CONFIGURATION_ERROR.to_owned(),
        message: "Schronuの設定を読み込めませんでした。".to_owned(),
        retry_advice: RetryAdvice::ManualCheck,
        current_actual_work_seconds: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Clock, EnvironmentWebOperations};
    use crate::{
        web_error_codes, CompleteSessionRequest, DeferMode, DeferPlan, DeferTaskRequest,
        ListAllTasksRequest, ListCompletedTasksRequest, ListTasksRequest, RecordSessionRequest,
        RoutineLoadReport, WebOperations,
    };
    use chrono::{DateTime, Local, NaiveDate, TimeZone};
    use schronu::adapter::{
        controller::{RoutineLoadReportDto, RoutineLoadRowDto},
        gateway::task_repository::TaskRepository,
    };
    use schronu::application::interface::TaskRepositoryTrait;
    use schronu::entity::task::{Status, TaskHandle};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn rho_history_endpointは選択日と観測時点を維持して履歴を返す() {
        use crate::app::web_endpoint::rho_history;
        use dioxus::fullstack::{axum::http::Request, FullstackContext};
        use futures::executor::block_on;

        let fixture = Fixture::new();
        let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
        fixture.seed_completed_tasks(now);
        let config = fixture.config.clone();
        let storage = fixture.storage.clone();
        let worker = crate::WebWorkerHandle::spawn(move || {
            EnvironmentWebOperations::with_environment_and_clock(
                Some(config.into_os_string()),
                Some(storage.into_os_string()),
                CountingClock {
                    now,
                    calls: Arc::new(AtomicUsize::new(0)),
                },
            )
        });
        let mut http_request = Request::builder().body(()).unwrap();
        http_request.extensions_mut().insert(worker);
        let context = FullstackContext::new(http_request.into_parts().0);
        let read = |logical_date: &str| {
            block_on(
                context
                    .clone()
                    .scope(rho_history(ListCompletedTasksRequest {
                        logical_date: logical_date.to_owned(),
                    })),
            )
            .expect("transport must succeed")
        };
        let current = read("2026-09-05").unwrap();
        assert_eq!(current.observed, now.timestamp());
        assert!(current.today);
        assert_eq!(current.completed.len(), 2);
        let past = read("2026-09-04").unwrap();
        assert!(!past.today);
        assert!(past.completed.is_empty());
        assert_eq!(
            read("2026-9-5").unwrap_err().code,
            web_error_codes::INVALID_INPUT
        );
    }

    #[test]
    fn offline_endpointは保存範囲と再送結果を同じstorageへ反映する() {
        use crate::app::web_endpoint::{prepare_offline, sync_offline_operation};
        use crate::{OfflineBundle, OfflineOperation, OfflineOperationKind};
        use dioxus::fullstack::{axum::http::Request, FullstackContext};
        use futures::executor::block_on;

        let fixture = Fixture::new();
        let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
        let task_id = fixture.seed_task(now).to_string();
        let active_id = uuid::Uuid::new_v4();
        let active_url = "https://example.com/active";
        let active =
            TaskHandle::with_identity(&format!("期間外 {active_url}"), active_id, now).unwrap();
        active.set_estimated_work_seconds(600).unwrap();
        active
            .set_start_time(now + chrono::Duration::days(10))
            .unwrap();
        let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
        repository.reload_if_changed(now).unwrap();
        repository.start_new_project(active).unwrap();
        repository.save().unwrap();
        let config = fixture.config.clone();
        let storage = fixture.storage.clone();
        let worker = crate::WebWorkerHandle::spawn(move || {
            EnvironmentWebOperations::with_environment_and_clock(
                Some(config.into_os_string()),
                Some(storage.into_os_string()),
                CountingClock {
                    now,
                    calls: Arc::new(AtomicUsize::new(0)),
                },
            )
        });
        let mut http_request = Request::builder().body(()).unwrap();
        http_request.extensions_mut().insert(worker);
        let context = FullstackContext::new(http_request.into_parts().0);
        let saved = block_on(context.clone().scope(prepare_offline(None)))
            .unwrap()
            .unwrap();
        assert_eq!(saved.days.len(), 7);
        assert_eq!(saved.load.band_days.len(), 14);
        assert_eq!(saved.load.routine_load.horizon_day_count, 28);
        assert!(saved.splittable_task_ids.contains(&task_id));
        assert!(saved.task_links.is_empty());
        let restored: OfflineBundle =
            serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(restored.rho_days.len(), 7);
        assert_eq!(restored.rho_days, saved.rho_days);
        assert_eq!(restored.obsidian_search_uris, saved.obsidian_search_uris);
        let request = OfflineOperation {
            operation_id: uuid::Uuid::new_v4().to_string(),
            task_id: task_id.clone(),
            kind: OfflineOperationKind::Record,
            started_at_epoch_ms: now.timestamp_millis() - 40_000,
            ended_at_epoch_ms: now.timestamp_millis() - 10_000,
            expected_actual_work_seconds: 60,
            expected_estimated_work_seconds: None,
        };
        for _ in 0..2 {
            block_on(
                context
                    .clone()
                    .scope(sync_offline_operation(request.clone())),
            )
            .unwrap()
            .unwrap();
        }
        let updated = block_on(context.scope(prepare_offline(Some(vec![
            active_id.simple().to_string(),
            "invalid".into(),
        ]))))
        .unwrap()
        .unwrap();
        assert_eq!(
            updated.task_links,
            BTreeMap::from([(active_id.to_string(), active_url.to_owned())])
        );
        assert_eq!(
            updated.obsidian_search_uris[&active_id.to_string()],
            format!("obsidian://search?vault=Obsidian-Work&query={active_id}")
        );
        let row = updated
            .days
            .values()
            .flatten()
            .find(|row| row.task.task_id.as_ref() == Some(&task_id))
            .unwrap();
        assert_eq!(row.task.actual_work_seconds, 90);
    }

    #[test]
    fn obsidian_endpointは実serviceで設定vaultを解決し不正uuidと不存在を区別する() {
        use dioxus::fullstack::{axum::http::Request, FullstackContext};
        let fixture = Fixture::new();
        let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
        let task_id = fixture.seed_task(now);
        let calls = Arc::new(AtomicUsize::new(0));
        let clock_calls = Arc::clone(&calls);
        let config = fixture.config.clone();
        let storage = fixture.storage.clone();
        let worker = crate::WebWorkerHandle::spawn(move || {
            EnvironmentWebOperations::with_environment_and_clock(
                Some(config.into_os_string()),
                Some(storage.into_os_string()),
                CountingClock {
                    now,
                    calls: clock_calls,
                },
            )
        });
        let mut request = Request::builder().body(()).unwrap();
        request.extensions_mut().insert(worker);
        let context = FullstackContext::new(request.into_parts().0);
        let resolve = |id: String| {
            futures::executor::block_on(
                context
                    .clone()
                    .scope(super::super::web_endpoint::resolve_obsidian_search_uri(id)),
            )
            .unwrap()
        };
        let error = resolve("invalid uuid".into()).unwrap_err();
        assert_eq!(error.code, web_error_codes::INVALID_INPUT);
        assert_eq!(error.message, "task_idはUUID形式で指定してください。");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            resolve(task_id.to_string()).unwrap(),
            format!("obsidian://search?vault=Obsidian-Work&query={task_id}")
        );
        let error = resolve(uuid::Uuid::nil().to_string()).unwrap_err();
        assert_eq!(error.code, web_error_codes::TASK_NOT_FOUND);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn 七操作は現在時刻を各1回だけ取得して同じ値をserviceとwireへ渡す() {
        let fixture = Fixture::new();
        let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
        let task_id = fixture.seed_task(now);
        let calls = Arc::new(AtomicUsize::new(0));
        let mut operations = EnvironmentWebOperations::with_environment_and_clock(
            Some(fixture.config.clone().into_os_string()),
            Some(fixture.storage.clone().into_os_string()),
            CountingClock {
                now,
                calls: Arc::clone(&calls),
            },
        );

        let bootstrap = operations.bootstrap().unwrap();
        assert_eq!(bootstrap.observed_at_epoch_ms, now.timestamp_millis());
        let listed = operations
            .list_tasks(ListTasksRequest {
                logical_date: "2026-09-05".to_owned(),
            })
            .unwrap();
        assert_eq!(listed.snapshot.observed_at_epoch_ms, now.timestamp_millis());
        let all = operations
            .list_all_tasks(ListAllTasksRequest { cursor: None })
            .unwrap();
        assert_eq!(all.snapshot.observed_at_epoch_ms, now.timestamp_millis());
        assert_eq!(all.data.next_cursor, None);
        assert_eq!(all.data.rows.len(), 1);
        let row = &all.data.rows[0];
        assert_eq!(row.task.task_id, Some(task_id.hyphenated().to_string()));
        assert_eq!(row.task.task_name, "environment all task");
        assert_eq!(
            row.display_task_name.as_deref(),
            Some("environment all task")
        );
        assert_eq!(row.task.estimated_work_seconds, 600);
        assert_eq!(row.task.actual_work_seconds, 60);
        assert_eq!(row.segment_index, 0);
        assert_eq!(row.schedule_date, "2026-09-05");
        assert_eq!(
            row.deadline_epoch_ms,
            Some((now + chrono::Duration::hours(1)).timestamp_millis())
        );
        assert!(!row.deadline_label.is_empty());
        assert!(!row.misses_deadline);
        assert!(row.is_leaf);
        let selected = operations.auto_session(None).unwrap();
        assert_eq!(
            selected.snapshot.observed_at_epoch_ms,
            now.timestamp_millis()
        );

        let invalid_request = RecordSessionRequest {
            task_id: "invalid".to_owned(),
            started_at_epoch_ms: now.timestamp_millis(),
            ended_at_epoch_ms: None,
            expected_actual_work_seconds: 0,
        };
        let invalid_complete_request = CompleteSessionRequest {
            task_id: invalid_request.task_id.clone(),
            started_at_epoch_ms: invalid_request.started_at_epoch_ms,
            ended_at_epoch_ms: invalid_request.ended_at_epoch_ms,
            expected_actual_work_seconds: invalid_request.expected_actual_work_seconds,
            record_elapsed_seconds: true,
        };
        assert_eq!(
            operations
                .defer_task(DeferTaskRequest {
                    task_id: "invalid".to_owned(),
                    selected_logical_date: "2026-09-05".to_owned(),
                    expected_plan: DeferPlan {
                        mode: DeferMode::Normal,
                        requested_pending_until_epoch_ms: now.timestamp_millis(),
                        effective_pending_until_epoch_ms: None,
                        repetition_interval_days: None,
                    },
                })
                .unwrap_err()
                .code,
            web_error_codes::INVALID_INPUT
        );
        assert_eq!(
            operations
                .record_session(invalid_request.clone())
                .unwrap_err()
                .code,
            web_error_codes::INVALID_INPUT
        );
        assert_eq!(
            operations
                .complete_session(invalid_complete_request)
                .unwrap_err()
                .code,
            web_error_codes::INVALID_INPUT
        );
        assert_eq!(calls.load(Ordering::SeqCst), 7);
    }

    #[test]
    fn 初期化失敗をcacheせず設定修復後に同じinstanceで再試行できる() {
        let fixture = Fixture::new_without_config();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut operations = EnvironmentWebOperations::with_environment_and_clock(
            Some(fixture.config.clone().into_os_string()),
            Some(fixture.storage.clone().into_os_string()),
            CountingClock {
                now: Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap(),
                calls: Arc::clone(&calls),
            },
        );

        assert_eq!(
            operations.bootstrap().unwrap_err().code,
            web_error_codes::CONFIGURATION_ERROR
        );
        fixture.write_config();
        assert!(operations.bootstrap().is_ok());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn completedはstrictな日付をserviceへ渡しsnapshotと完了行を保持する() {
        let fixture = Fixture::new();
        let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
        let expected = fixture.seed_completed_tasks(now);
        let calls = Arc::new(AtomicUsize::new(0));
        let mut operations = EnvironmentWebOperations::with_environment_and_clock(
            Some(fixture.config.clone().into_os_string()),
            Some(fixture.storage.clone().into_os_string()),
            CountingClock {
                now,
                calls: Arc::clone(&calls),
            },
        );

        let completed = operations
            .list_completed_tasks(ListCompletedTasksRequest {
                logical_date: "2026-09-05".to_owned(),
            })
            .unwrap();

        assert_eq!(
            completed.snapshot.observed_at_epoch_ms,
            now.timestamp_millis()
        );
        assert_eq!(completed.snapshot.logical_date, "2026-09-05");
        assert_eq!(completed.data.rows.len(), 2);
        assert_eq!(
            completed.data.rows[0].task_id,
            expected[0].hyphenated().to_string()
        );
        assert_eq!(completed.data.rows[0].task_name, "earlier project");
        assert_eq!(completed.data.rows[0].project_name, "earlier project");
        assert_eq!(
            completed.data.rows[0].completed_at_epoch_ms,
            (now - chrono::Duration::hours(2)).timestamp_millis()
        );
        assert_eq!(completed.data.rows[0].actual_work_seconds, 11);
        assert_eq!(completed.data.rows[0].estimated_work_seconds, 12);
        assert_eq!(
            completed.data.rows[1].task_id,
            expected[1].hyphenated().to_string()
        );
        assert_eq!(completed.data.total_actual_work_seconds, 32);
        assert_eq!(completed.data.available_seconds, 46_859);
        assert_eq!(completed.data.recorded_percentage, Some(0));

        let error = operations
            .list_completed_tasks(ListCompletedTasksRequest {
                logical_date: "2026-9-5".to_owned(),
            })
            .unwrap_err();
        assert_eq!(error.code, web_error_codes::INVALID_INPUT);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn 繰返負荷dtoからwireへ平均最大日と期間を保持する() {
        let report = RoutineLoadReport::from(RoutineLoadReportDto {
            start_date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 10, 30).unwrap(),
            horizon_day_count: 28,
            forecast_by_date: Default::default(),
            full_day_available_seconds_by_date: BTreeMap::from([
                (NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(), 36_000),
                (NaiveDate::from_ymd_opt(2026, 10, 4).unwrap(), 40_000),
            ]),
            rows: vec![RoutineLoadRowDto {
                project_task_id: uuid::Uuid::from_u128(1).hyphenated().to_string(),
                project_name: "健康".to_owned(),
                routine_task_id: uuid::Uuid::from_u128(2).hyphenated().to_string(),
                routine_name: "運動".to_owned(),
                repetition_interval_days: 2,
                total_work_seconds: 28 * 60 * 60,
                occurrence_day_count: 14,
                average_work_seconds: 7_199,
                peak_date: NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
                peak_work_seconds: 7_201,
                duration_stddev_seconds: None,
                historical_mean_difference_seconds_by_date: BTreeMap::from([
                    (NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(), -900),
                    (NaiveDate::from_ymd_opt(2026, 10, 6).unwrap(), 0),
                    (NaiveDate::from_ymd_opt(2026, 10, 7).unwrap(), 900),
                ]),
                work_seconds_by_date: BTreeMap::from([(
                    NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
                    7_201,
                )]),
            }],
        });

        assert_eq!(report.horizon_day_count, 28);
        assert_eq!(
            report.full_day_available_seconds_by_date,
            BTreeMap::from([
                ("2026-10-03".to_owned(), 36_000),
                ("2026-10-04".to_owned(), 40_000),
            ])
        );
        let row = &report.rows[0];
        assert_eq!(row.average_work_seconds, Some(7_199));
        assert_eq!(
            row.historical_mean_difference_seconds_by_date,
            BTreeMap::from([
                ("2026-10-05".to_owned(), -900),
                ("2026-10-06".to_owned(), 0),
                ("2026-10-07".to_owned(), 900),
            ])
        );
        assert_eq!(row.peak_date, "2026-10-05");
        assert_eq!(row.peak_work_seconds, 7_201);
        assert_eq!(
            row.work_seconds_by_date,
            BTreeMap::from([("2026-10-05".to_owned(), 7_201)])
        );
    }

    struct CountingClock {
        now: DateTime<Local>,
        calls: Arc<AtomicUsize>,
    }

    impl Clock for CountingClock {
        fn now(&mut self) -> DateTime<Local> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.now
        }
    }

    struct Fixture {
        root: PathBuf,
        storage: PathBuf,
        config: PathBuf,
        busy: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let fixture = Self::new_without_config();
            fixture.write_config();
            fixture
        }

        fn new_without_config() -> Self {
            static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!(
                "schronu-web-environment-{}-{id}",
                std::process::id()
            ));
            let storage = root.join("storage");
            fs::create_dir_all(&storage).unwrap();
            let busy = root.join("busy.yaml");
            let mut busy_yaml = String::from("days_of_week:\n");
            for day in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
                busy_yaml.push_str(&format!(
                    "  - day_of_week: {day}\n    busy_time_slots: []\n"
                ));
            }
            fs::write(&busy, busy_yaml).unwrap();
            let config = root.join("schronu.yaml");
            Self {
                root,
                storage,
                config,
                busy,
            }
        }

        fn write_config(&self) {
            fs::write(
                &self.config,
                format!(
                    "busy_time_slots_yaml_path: {}\nend_of_day_offset_minutes: 120\n",
                    self.busy.display()
                ),
            )
            .unwrap();
        }

        fn seed_task(&self, now: DateTime<Local>) -> uuid::Uuid {
            let task_id = uuid::Uuid::from_u128(0x2026_0905_ffff);
            let task = TaskHandle::with_identity("environment all task", task_id, now).unwrap();
            task.set_estimated_work_seconds(600).unwrap();
            task.set_actual_work_seconds(60).unwrap();
            task.set_deadline_time_opt(Some(now + chrono::Duration::hours(1)))
                .unwrap();
            let mut repository = TaskRepository::new(self.storage.to_str().unwrap());
            repository.sync_clock(now).unwrap();
            repository.load().unwrap();
            repository.start_new_project(task).unwrap();
            repository.save().unwrap();
            task_id
        }

        fn seed_completed_tasks(&self, now: DateTime<Local>) -> [uuid::Uuid; 2] {
            let earlier_id = uuid::Uuid::from_u128(1);
            let later_id = uuid::Uuid::from_u128(2);
            let earlier = TaskHandle::with_identity("earlier project", earlier_id, now).unwrap();
            earlier.set_orig_status(Status::Done).unwrap();
            earlier
                .set_end_time_opt(Some(now - chrono::Duration::hours(2)))
                .unwrap();
            earlier.set_actual_work_seconds(11).unwrap();
            earlier.set_estimated_work_seconds(12).unwrap();
            let later = TaskHandle::with_identity("later project", later_id, now).unwrap();
            later.set_orig_status(Status::Done).unwrap();
            later
                .set_end_time_opt(Some(now - chrono::Duration::hours(1)))
                .unwrap();
            later.set_actual_work_seconds(21).unwrap();
            later.set_estimated_work_seconds(22).unwrap();
            let mut repository = TaskRepository::new(self.storage.to_str().unwrap());
            repository.sync_clock(now).unwrap();
            repository.load().unwrap();
            repository.start_new_project(later).unwrap();
            repository.start_new_project(earlier).unwrap();
            repository.save().unwrap();
            [earlier_id, later_id]
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
    #[test]
    fn session_start_time_survives_dto_to_wire_conversion() {
        let dto = serde_json::from_value::<super::SessionTaskDto>(serde_json::json!({
            "task_id": "00000000-0000-4000-8000-000000000001",
            "task_name": "session metadata contract",
            "estimated_work_seconds": 600,
            "actual_work_seconds": 0,
            "start_time_epoch_ms": 1788568100000_i64
        }))
        .unwrap();
        let wire: super::SessionTask = dto.into();
        assert_eq!(wire.start_time_epoch_ms, Some(1788568100000));
    }

    #[test]
    fn 前倒し日数と開始時刻とpendingは日付別と全件のdtoからwireへ保持する() {
        use super::{AllTaskRow, AllTaskRowDto, ScheduledTaskRow, ScheduledTaskRowDto};
        let value = serde_json::json!({
            "task": {"task_id": "00000000-0000-4000-8000-000000000001", "task_name": "contract task", "estimated_work_seconds": 600, "actual_work_seconds": 0, "start_time_epoch_ms": 1788568100000_i64, "pending_until_epoch_ms": 1788654500000_i64},
            "display_task_name": "contract task", "advanceable_days": 3,
            "schedule_start_epoch_ms": 1788568200000_i64,
            "schedule_end_epoch_ms": 1788568800000_i64,
            "schedule_date": "2026-09-05", "segment_index": 0,
            "deadline_epoch_ms": null, "deadline_label": "", "misses_deadline": false, "is_leaf": true
        });
        let daily: ScheduledTaskRow = serde_json::from_value::<ScheduledTaskRowDto>(value.clone())
            .unwrap()
            .into();
        let all: AllTaskRow = serde_json::from_value::<AllTaskRowDto>(value)
            .unwrap()
            .into();
        assert_eq!(daily.advanceable_days, 3);
        assert_eq!(all.advanceable_days, 3);
        assert_eq!(daily.task.start_time_epoch_ms, Some(1788568100000));
        assert_eq!(all.task.start_time_epoch_ms, Some(1788568100000));
        assert_eq!(daily.task.pending_until_epoch_ms, Some(1788654500000));
        assert_eq!(all.task.pending_until_epoch_ms, Some(1788654500000));
    }
}
