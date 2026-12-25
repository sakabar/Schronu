#[path = "web_service/all_tasks.rs"]
mod all_tasks;
#[path = "web_service/error.rs"]
mod error;
#[path = "web_service/offline.rs"]
mod offline;
#[path = "web_service/rho_history.rs"]
mod rho_history;
pub use offline::{OfflineBundleDto, OfflineOperationDto, OfflineOperationKind};
#[path = "web_service/model.rs"]
mod model;
#[path = "web_service/read_model.rs"]
mod read_model;

#[cfg(test)]
#[path = "all_tasks_performance_tests.rs"]
mod all_tasks_performance_tests;

pub use error::{WebReadError, WebReadOverflowError};
pub use model::{
    AllTaskPageDto, AllTaskRowDto, BandDayDto, BandDurationsDto, CompletedTaskReportDto,
    CompletedTaskRowDto, DeadlineDisplayKind, DeferModeDto, DeferPlanDto, LoadDataDto,
    RoutineLoadReportDto, RoutineLoadRowDto, ScheduleOccurrenceDto, ScheduledTaskDto,
    ScheduledTaskRowDto, ServerSnapshot, SessionTaskDto, TaskDisplayKind, WebSuccess,
};
pub(super) use read_model::{
    build_all_task_rows, build_auto_session_dto_with_minutes, build_band_days,
    build_scheduled_task_rows, classify_task_display_kind, completed_task_row_dto,
};
#[cfg(test)]
pub(super) use read_model::{
    build_auto_session_dto, build_server_snapshot, calculate_buffer_seconds,
};

use super::web_session_write::{
    prepare_add_actual_work_input, prepare_complete_task_input, prepare_defer_task_input,
    prepare_work_slice_input, CompleteSessionRequest, DeferTaskRequest, RecordSessionRequest,
    RecordSessionResult,
};
use crate::adapter::gateway::free_time_manager::FreeTimeManager;
use crate::adapter::gateway::schronu_config::SchronuConfig;
use crate::adapter::gateway::storage_lock::{LockMode, StorageLock, StorageLockError};
use crate::adapter::gateway::task_repository::TaskRepository;
use crate::application::completed_task_report::build_completed_task_report;
use crate::application::interface::{FreeTimeManagerTrait, TaskRepositoryTrait};
use crate::application::repository_transaction::{
    run_repository_transaction, RepositoryTransactionError,
};
use crate::application::schedule_use_case::{get_schedule, ScheduledTaskView};
use crate::application::task_link::resolve_task_link_by_id;
use crate::application::task_use_case::{
    add_actual_work, complete_task_with_sample_exclusion, complete_work_slice, create_task,
    estimated_work_seconds_from_minutes, execute_defer_task_plan,
    find_defer_time_for_selected_date, get_task, set_estimate, validate_task_name,
    ApplicationError, CompleteTaskInput, CompleteTaskOutput, CompleteWorkSliceInput,
    CreateTaskInput, TaskCreationDay, TaskFactory,
};
use all_tasks::AllTaskSnapshots;
use chrono::{DateTime, Local, NaiveDate};
use error::{WebReadCoreError, WebReadOperationError};
use read_model::{build_server_snapshot_from_schedule, build_server_snapshot_with_offset};
use std::collections::HashMap;
use std::path::PathBuf;
use uuid::Uuid;

pub struct WebService {
    storage_directory: PathBuf,
    task_repository: Option<TaskRepository>,
    free_time_manager: FreeTimeManager,
    config: SchronuConfig,
    repository_state_uncertain: bool,
    mutation_repository_factory: Box<dyn Fn(&str) -> TaskRepository>,
    all_task_snapshots: AllTaskSnapshots,
}

fn ensure_completed_estimate(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
) -> Result<(), ApplicationError> {
    let task = get_task(repository, task_id)?.ok_or(ApplicationError::TaskNotFound(task_id))?;
    if task.estimated_work_seconds < 1 {
        set_estimate(repository, task_id, 1)?;
    }
    Ok(())
}

fn load_from_schedule(
    repository: &TaskRepository,
    free_time_manager: &mut FreeTimeManager,
    schedule: &[ScheduledTaskView],
    operation_now: DateTime<Local>,
    offset: i64,
) -> Result<LoadDataDto, WebReadCoreError> {
    Ok(LoadDataDto {
        repetition_skip_sources: crate::application::repetition_skip::repetition_skip_sources(
            repository, schedule,
        )
        .map_err(WebReadCoreError::Application)?,
        band_days: build_band_days(
            repository,
            free_time_manager,
            schedule,
            operation_now,
            offset,
        )?,
        routine_load: read_model::build_routine_load_report_dto(
            repository,
            free_time_manager,
            schedule,
            operation_now,
            offset,
        )?,
    })
}

fn apply_work_slice(
    repository: &mut TaskRepository,
    input: CompleteWorkSliceInput,
    operation_now: DateTime<Local>,
) -> Result<(), ApplicationError> {
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(operation_now, &mut next_id);
    let child = complete_work_slice(repository, input, &mut factory)?;
    ensure_completed_estimate(repository, child)
}

fn apply_completion(
    repository: &mut TaskRepository,
    input: CompleteTaskInput,
    exclude_from_duration_statistics: bool,
    operation_now: DateTime<Local>,
    free_time_manager: &mut FreeTimeManager,
    end_of_day_offset_minutes: i64,
) -> Result<CompleteTaskOutput, ApplicationError> {
    let task_id = input.task_id;
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(operation_now, &mut next_id);
    let completed = complete_task_with_sample_exclusion(
        repository,
        input,
        exclude_from_duration_statistics,
        &mut factory,
        free_time_manager,
        end_of_day_offset_minutes,
    )?;
    ensure_completed_estimate(repository, task_id)?;
    Ok(completed)
}

impl WebService {
    pub fn resolve_obsidian_search_uri_at(
        &mut self,
        operation_now: DateTime<Local>,
        task_id: Uuid,
    ) -> Result<String, WebReadError> {
        let vault_name = self.config.obsidian_vault_name.clone();
        self.run_at(operation_now, |repository, _, _| {
            crate::application::obsidian_search::resolve_obsidian_search_uri(
                repository,
                task_id,
                &vault_name,
            )
            .map_err(WebReadCoreError::Application)
        })
    }

    pub fn resolve_task_link_at(
        &mut self,
        operation_now: DateTime<Local>,
        task_id: Uuid,
    ) -> Result<Option<String>, WebReadError> {
        self.run_at(operation_now, |repository, _, _| {
            resolve_task_link_by_id(repository, task_id).map_err(WebReadCoreError::Application)
        })
    }

    pub fn set_repetition_skip_at(
        &mut self,
        operation_now: DateTime<Local>,
        source_task_id: Uuid,
        deadline: Option<DateTime<Local>>,
        expected_first_deadline: Option<DateTime<Local>>,
        expected_generation_token: Option<String>,
        skipped: bool,
    ) -> Result<ServerSnapshot, WebReadError> {
        self.run_mutation_at(operation_now, |repository, free_time_manager, offset| {
            let schedule = get_schedule(repository).map_err(WebReadCoreError::Application)?;
            let changed = crate::application::repetition_skip::set_repetition_skip(
                repository,
                &schedule,
                source_task_id,
                deadline,
                expected_first_deadline,
                expected_generation_token.as_deref(),
                skipped,
            )
            .map_err(WebReadCoreError::Application)?;
            let snapshot = build_server_snapshot_with_offset(
                repository,
                free_time_manager,
                operation_now,
                offset,
            )?;
            Ok((snapshot, changed))
        })
    }

    pub fn create_task_at(
        &mut self,
        operation_now: DateTime<Local>,
        name: String,
        estimated_work_minutes: Option<i64>,
        creation_day: TaskCreationDay,
    ) -> Result<(ServerSnapshot, String, i64), WebReadError> {
        self.run_mutation_at(operation_now, |repository, free_time_manager, offset| {
            let pending_until = creation_day
                .pending_until_with_policy(operation_now, repository.logical_date_time_policy())
                .map_err(WebReadCoreError::Application)?;
            validate_task_name(&name, "name").map_err(WebReadCoreError::Application)?;
            let estimated_work_seconds = estimated_work_minutes
                .map(estimated_work_seconds_from_minutes)
                .transpose()
                .map_err(WebReadCoreError::Application)?;
            let mut next_id = uuid::Uuid::new_v4;
            let mut factory = TaskFactory::new(operation_now, &mut next_id);
            let task_id = create_task(
                repository,
                CreateTaskInput {
                    name,
                    estimated_work_seconds,
                    pending_until: Some(pending_until),
                },
                &mut factory,
            )
            .map_err(WebReadCoreError::Application)?;
            let snapshot = build_server_snapshot_with_offset(
                repository,
                free_time_manager,
                operation_now,
                offset,
            )?;
            Ok((
                (
                    snapshot,
                    task_id.to_string(),
                    pending_until.timestamp_millis(),
                ),
                true,
            ))
        })
    }

    pub fn new(storage_directory: PathBuf, config: SchronuConfig) -> Self {
        let policy = config.logical_date_time_policy();
        let task_repository = storage_directory.to_str().map(|path| {
            let mut repository = TaskRepository::new(path);
            repository.set_logical_date_time_policy(policy);
            repository
        });
        let mut free_time_manager = FreeTimeManager::new();
        free_time_manager.set_logical_date_time_policy(policy);
        Self {
            storage_directory,
            task_repository,
            free_time_manager,
            config,
            repository_state_uncertain: false,
            mutation_repository_factory: Box::new(TaskRepository::new),
            all_task_snapshots: AllTaskSnapshots::default(),
        }
    }

    pub fn list_all_tasks_at(
        &mut self,
        operation_now: DateTime<Local>,
        cursor: Option<String>,
    ) -> Result<WebSuccess<AllTaskPageDto>, WebReadError> {
        if let Some(cursor) = cursor {
            return self.all_task_snapshots.next_page(&cursor);
        }
        let (snapshot, rows) =
            self.run_at(operation_now, |repository, free_time_manager, offset| {
                let schedule = get_schedule(repository).map_err(WebReadCoreError::Application)?;
                let rows =
                    build_all_task_rows(repository, &schedule, repository.get_last_synced_time())?;
                let snapshot = build_server_snapshot_from_schedule(
                    repository,
                    free_time_manager,
                    operation_now,
                    &schedule,
                    offset,
                )?;
                Ok((snapshot, rows))
            })?;
        Ok(self.all_task_snapshots.first_page(snapshot, rows))
    }

    pub fn load_band_at(
        &mut self,
        operation_now: DateTime<Local>,
    ) -> Result<WebSuccess<LoadDataDto>, WebReadError> {
        self.run_at(operation_now, |repository, free_time_manager, offset| {
            let schedule = get_schedule(repository).map_err(WebReadCoreError::Application)?;
            let data = load_from_schedule(
                repository,
                free_time_manager,
                &schedule,
                operation_now,
                offset,
            )?;
            let snapshot = build_server_snapshot_from_schedule(
                repository,
                free_time_manager,
                operation_now,
                &schedule,
                offset,
            )?;
            Ok(WebSuccess { snapshot, data })
        })
    }

    pub fn bootstrap_at(
        &mut self,
        operation_now: DateTime<Local>,
    ) -> Result<ServerSnapshot, WebReadError> {
        self.run_at(operation_now, |repository, free_time_manager, offset| {
            build_server_snapshot_with_offset(repository, free_time_manager, operation_now, offset)
        })
    }

    pub fn list_tasks_at(
        &mut self,
        operation_now: DateTime<Local>,
        logical_date: NaiveDate,
    ) -> Result<WebSuccess<Vec<ScheduledTaskRowDto>>, WebReadError> {
        self.run_at(operation_now, |repository, free_time_manager, offset| {
            let schedule = get_schedule(repository).map_err(WebReadCoreError::Application)?;
            let data = build_scheduled_task_rows(
                repository,
                free_time_manager,
                &schedule,
                logical_date,
                repository.get_last_synced_time(),
                offset,
            )?;
            let snapshot = build_server_snapshot_from_schedule(
                repository,
                free_time_manager,
                operation_now,
                &schedule,
                offset,
            )?;
            Ok(WebSuccess { snapshot, data })
        })
    }

    pub fn list_completed_tasks_at(
        &mut self,
        operation_now: DateTime<Local>,
        logical_date: NaiveDate,
    ) -> Result<WebSuccess<CompletedTaskReportDto>, WebReadError> {
        self.run_at(operation_now, |repository, free_time_manager, offset| {
            let report =
                build_completed_task_report(repository, free_time_manager, logical_date, offset)
                    .map_err(WebReadCoreError::Application)?;
            let mut task_kind_cache = HashMap::new();
            let data = CompletedTaskReportDto {
                rows: report
                    .rows
                    .into_iter()
                    .map(|row| {
                        let task_display_kind = classify_task_display_kind(
                            repository,
                            row.task_id,
                            &mut task_kind_cache,
                        )?;
                        Ok(completed_task_row_dto(row, task_display_kind))
                    })
                    .collect::<Result<Vec<_>, WebReadCoreError>>()?,
                in_progress_actual_work_seconds: report.in_progress_actual_work_seconds,
                total_actual_work_seconds: report.total_actual_work_seconds,
                available_seconds: report.available_seconds,
                recorded_percentage: report.recorded_percentage,
            };
            let snapshot = build_server_snapshot_with_offset(
                repository,
                free_time_manager,
                operation_now,
                offset,
            )?;
            Ok(WebSuccess { snapshot, data })
        })
    }

    pub fn auto_session_at(
        &mut self,
        operation_now: DateTime<Local>,
    ) -> Result<WebSuccess<Option<SessionTaskDto>>, WebReadError> {
        self.auto_session_at_with_minutes(operation_now, None)
    }

    pub fn auto_session_at_with_minutes(
        &mut self,
        operation_now: DateTime<Local>,
        max_minutes: Option<i64>,
    ) -> Result<WebSuccess<Option<SessionTaskDto>>, WebReadError> {
        self.run_at(operation_now, |repository, free_time_manager, offset| {
            let data = build_auto_session_dto_with_minutes(repository, operation_now, max_minutes)
                .map_err(WebReadCoreError::Application)?;
            let snapshot = build_server_snapshot_with_offset(
                repository,
                free_time_manager,
                operation_now,
                offset,
            )?;
            Ok(WebSuccess { snapshot, data })
        })
    }

    pub fn record_session_at(
        &mut self,
        operation_now: DateTime<Local>,
        request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebReadError> {
        let input = prepare_add_actual_work_input(request, operation_now)
            .map_err(WebReadError::InvalidInput)?;
        self.run_mutation_at(operation_now, |repository, free_time_manager, offset| {
            let actual_work_seconds =
                add_actual_work(repository, input).map_err(WebReadCoreError::Application)?;
            let snapshot = build_server_snapshot_with_offset(
                repository,
                free_time_manager,
                operation_now,
                offset,
            )?;
            Ok((
                WebSuccess {
                    snapshot,
                    data: RecordSessionResult {
                        actual_work_seconds,
                    },
                },
                true,
            ))
        })
    }

    pub fn complete_work_slice_at(
        &mut self,
        operation_now: DateTime<Local>,
        request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebReadError> {
        let input =
            prepare_work_slice_input(request, operation_now).map_err(WebReadError::InvalidInput)?;
        self.run_mutation_at(operation_now, |repository, free_time_manager, offset| {
            let actual_work_seconds = input.expected_actual_work_seconds.unwrap_or_default();
            apply_work_slice(repository, input, operation_now)
                .map_err(WebReadCoreError::Application)?;
            let snapshot = build_server_snapshot_with_offset(
                repository,
                free_time_manager,
                operation_now,
                offset,
            )?;
            Ok((
                WebSuccess {
                    snapshot,
                    data: RecordSessionResult {
                        actual_work_seconds,
                    },
                },
                true,
            ))
        })
    }

    pub fn defer_task_at(
        &mut self,
        operation_now: DateTime<Local>,
        request: DeferTaskRequest,
    ) -> Result<ServerSnapshot, WebReadError> {
        let input = prepare_defer_task_input(request).map_err(WebReadError::InvalidInput)?;
        self.run_mutation_at(operation_now, |repository, free_time_manager, offset| {
            let requested_pending_until = find_defer_time_for_selected_date(
                repository.get_last_synced_time(),
                input.selected_logical_date,
                free_time_manager,
                offset,
            )
            .map_err(WebReadCoreError::Application)?;
            execute_defer_task_plan(
                repository,
                input.task_id,
                requested_pending_until,
                &input.expected_plan,
                free_time_manager,
            )
            .map_err(WebReadCoreError::Application)?;
            let snapshot = build_server_snapshot_with_offset(
                repository,
                free_time_manager,
                operation_now,
                offset,
            )?;
            Ok((snapshot, true))
        })
    }

    pub fn complete_session_at(
        &mut self,
        operation_now: DateTime<Local>,
        request: CompleteSessionRequest,
    ) -> Result<WebSuccess<Option<SessionTaskDto>>, WebReadError> {
        let exclude_from_duration_statistics = !request.record_elapsed_seconds;
        let input = prepare_complete_task_input(request, operation_now)
            .map_err(WebReadError::InvalidInput)?;
        self.run_mutation_at(operation_now, |repository, free_time_manager, offset| {
            let completed = apply_completion(
                repository,
                input,
                exclude_from_duration_statistics,
                operation_now,
                free_time_manager,
                offset,
            )
            .map_err(WebReadCoreError::Application)?;
            let data = completed
                .next_focus_task_id
                .map(|task_id| {
                    get_task(repository, task_id)?.ok_or(ApplicationError::TaskNotFound(task_id))
                })
                .transpose()
                .map_err(WebReadCoreError::Application)?
                .map(|task| read_model::session_task_dto_from_view(repository, task))
                .transpose()
                .map_err(WebReadCoreError::Application)?;
            let snapshot = build_server_snapshot_with_offset(
                repository,
                free_time_manager,
                operation_now,
                offset,
            )?;
            Ok((WebSuccess { snapshot, data }, true))
        })
    }

    fn busy_time_slots_path(&self) -> Result<&str, WebReadError> {
        self.config
            .busy_time_slots_yaml_path
            .to_str()
            .ok_or_else(|| {
                WebReadError::PathEncoding(self.config.busy_time_slots_yaml_path.clone())
            })
    }

    fn run_at<T>(
        &mut self,
        operation_now: DateTime<Local>,
        operation: impl FnOnce(
            &mut TaskRepository,
            &mut FreeTimeManager,
            i64,
        ) -> Result<T, WebReadCoreError>,
    ) -> Result<T, WebReadError> {
        self.run_transaction_at(operation_now, |repository, free_time_manager, offset| {
            operation(repository, free_time_manager, offset).map(|output| (output, false))
        })
    }

    fn run_transaction_at<T>(
        &mut self,
        operation_now: DateTime<Local>,
        operation: impl FnOnce(
            &mut TaskRepository,
            &mut FreeTimeManager,
            i64,
        ) -> Result<(T, bool), WebReadCoreError>,
    ) -> Result<T, WebReadError> {
        let busy_time_slots_path = self.busy_time_slots_path()?.to_owned();
        let end_of_day_offset_minutes = self.config.end_of_day_offset_minutes;
        let storage_directory = &self.storage_directory;
        let task_repository = self
            .task_repository
            .as_mut()
            .ok_or_else(|| WebReadError::PathEncoding(self.storage_directory.clone()))?;
        let free_time_manager = &mut self.free_time_manager;

        Self::run_with_repository_at(
            storage_directory,
            task_repository,
            free_time_manager,
            &busy_time_slots_path,
            end_of_day_offset_minutes,
            operation_now,
            operation,
        )
        .map_err(WebReadError::from_transaction)
    }

    fn run_mutation_at<T>(
        &mut self,
        operation_now: DateTime<Local>,
        operation: impl FnOnce(
            &mut TaskRepository,
            &mut FreeTimeManager,
            i64,
        ) -> Result<(T, bool), WebReadCoreError>,
    ) -> Result<T, WebReadError> {
        self.ensure_mutation_available()?;
        let busy_time_slots_path = self.busy_time_slots_path()?.to_owned();
        let end_of_day_offset_minutes = self.config.end_of_day_offset_minutes;
        let storage_directory = &self.storage_directory;
        let storage_path = storage_directory
            .to_str()
            .ok_or_else(|| WebReadError::PathEncoding(storage_directory.clone()))?;
        let mut task_repository = (self.mutation_repository_factory)(storage_path);
        task_repository.set_logical_date_time_policy(self.config.logical_date_time_policy());
        let free_time_manager = &mut self.free_time_manager;

        let result = Self::run_with_repository_at(
            storage_directory,
            &mut task_repository,
            free_time_manager,
            &busy_time_slots_path,
            end_of_day_offset_minutes,
            operation_now,
            operation,
        );
        if result.is_ok() {
            // Publish only committed state; failed mutations remain isolated.
            self.task_repository = Some(task_repository);
        }
        self.finish_mutation_result(result)
    }

    fn ensure_mutation_available(&self) -> Result<(), WebReadError> {
        if self.repository_state_uncertain {
            Err(WebReadError::RepositoryPoisoned)
        } else {
            Ok(())
        }
    }

    #[cfg(test)]
    pub(super) fn set_mutation_repository_factory(
        &mut self,
        factory: impl Fn(&str) -> TaskRepository + 'static,
    ) {
        self.mutation_repository_factory = Box::new(factory);
    }

    fn finish_mutation_result<T>(
        &mut self,
        result: Result<T, RepositoryTransactionError<StorageLockError, WebReadOperationError>>,
    ) -> Result<T, WebReadError> {
        if matches!(result, Err(RepositoryTransactionError::StateUncertain(_))) {
            self.repository_state_uncertain = true;
        }
        result.map_err(WebReadError::from_transaction)
    }

    fn run_with_repository_at<T>(
        storage_directory: &std::path::Path,
        task_repository: &mut TaskRepository,
        free_time_manager: &mut FreeTimeManager,
        busy_time_slots_path: &str,
        end_of_day_offset_minutes: i64,
        operation_now: DateTime<Local>,
        operation: impl FnOnce(
            &mut TaskRepository,
            &mut FreeTimeManager,
            i64,
        ) -> Result<(T, bool), WebReadCoreError>,
    ) -> Result<T, RepositoryTransactionError<StorageLockError, WebReadOperationError>> {
        run_repository_transaction(
            task_repository,
            operation_now,
            || StorageLock::acquire(storage_directory, LockMode::Web),
            |repository| {
                free_time_manager
                    .load_busy_time_slots_from_file(busy_time_slots_path)
                    .map_err(WebReadOperationError::BusyTimeSlots)?;
                operation(repository, free_time_manager, end_of_day_offset_minutes)
                    .map_err(WebReadOperationError::Core)
            },
        )
    }
}

#[cfg(test)]
mod save_error_contract_tests {
    use super::*;
    use crate::application::interface::{TaskRepositoryError, TaskRepositoryOperation};

    fn save_error(retryable: bool) -> TaskRepositoryError {
        let source = std::io::Error::other("injected save failure");
        if retryable {
            TaskRepositoryError::retryable_save(source)
        } else {
            TaskRepositoryError::new(TaskRepositoryOperation::Save, source)
        }
    }

    #[test]
    fn retryable_save失敗は分類を公開しserviceをpoisonしない() {
        let mut service = WebService::new(PathBuf::from("unused"), SchronuConfig::default());

        let error = service
            .finish_mutation_result::<()>(Err(RepositoryTransactionError::SaveFailed(save_error(
                true,
            ))))
            .unwrap_err();

        assert!(matches!(error, WebReadError::RepositorySaveFailed(_)));
        assert!(!service.repository_state_uncertain);
    }

    #[test]
    fn state_uncertain失敗はserviceをpoisonして後続mutationを拒否する() {
        let mut service = WebService::new(PathBuf::from("unused"), SchronuConfig::default());
        let error = service
            .finish_mutation_result::<()>(Err(RepositoryTransactionError::StateUncertain(
                save_error(false),
            )))
            .unwrap_err();

        assert!(matches!(error, WebReadError::RepositoryStateUncertain(_)));
        assert!(service.repository_state_uncertain);
        assert!(matches!(
            service.ensure_mutation_available(),
            Err(WebReadError::RepositoryPoisoned)
        ));
    }
}

#[cfg(test)]
#[path = "web_service/cache_tests.rs"]
mod cache_tests;
