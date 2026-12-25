use super::error::{WebReadCoreError, WebReadOverflowError};
use super::{
    apply_completion, apply_work_slice, build_scheduled_task_rows,
    build_server_snapshot_from_schedule, load_from_schedule, LoadDataDto, ScheduledTaskRowDto,
    ServerSnapshot, WebReadError, WebService,
};
use crate::adapter::controller::web_session_write::{
    prepare_add_actual_work_input, prepare_complete_task_input, prepare_work_slice_input,
    CompleteSessionRequest, RecordSessionRequest,
};
use crate::adapter::gateway::task_repository::ReceiptStatus;
use crate::adapter::gateway::task_repository::TaskRepository;
use crate::application::daily_capacity::LogicalDateTimePolicyExt;
use crate::application::interface::TaskRepositoryTrait;
use crate::application::obsidian_search::make_obsidian_root_task_search_url_with_vault;
use crate::application::schedule_use_case::{get_schedule, scheduled_logical_dates};
use crate::application::task_link::resolve_task_link;
use crate::application::task_use_case::AddActualWorkInput;
use crate::application::task_use_case::{
    add_actual_work, get_task, ApplicationError, CompleteTaskInput, CompleteWorkSliceInput,
};
use crate::entity::task::{Status, TaskTreeError};
use chrono::{DateTime, Local};
use schronu_shared::task_name::is_http_task_link;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub struct OfflineBundleDto {
    pub snapshot: ServerSnapshot,
    pub buffer_work_seconds_by_task: BTreeMap<String, i64>,
    pub days: BTreeMap<String, Vec<ScheduledTaskRowDto>>,
    pub load: LoadDataDto,
    pub rho_days: BTreeMap<chrono::NaiveDate, schronu_shared::rho::RhoHistory>,
    pub splittable_task_ids: BTreeSet<String>,
    pub project_names: BTreeMap<String, String>,
    pub task_links: BTreeMap<String, String>,
    pub obsidian_search_uris: BTreeMap<String, String>,
    /// Saved parents that can receive a handoff, including their off-screen unfinished children.
    pub handoff_children: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineOperationKind {
    Record,
    Split,
    Complete,
    CompleteWithoutRecording,
}

#[derive(Clone, Debug, Serialize)]
pub struct OfflineOperationDto {
    pub operation_id: Uuid,
    pub task_id: Uuid,
    pub kind: OfflineOperationKind,
    pub started_at_epoch_ms: i64,
    pub ended_at_epoch_ms: i64,
    pub expected_actual_work_seconds: i64,
    pub expected_estimated_work_seconds: Option<i64>,
}

enum SessionWrite {
    Record(AddActualWorkInput),
    Split(CompleteWorkSliceInput, i64),
    Complete(CompleteTaskInput),
}

impl OfflineOperationDto {
    fn prepare(&self, now: DateTime<Local>) -> Result<SessionWrite, WebReadError> {
        if self.operation_id.is_nil() || self.task_id.is_nil() {
            return Err(WebReadError::Application(ApplicationError::InvalidInput {
                field: "offline_operation",
                reason: "operation and task IDs must not be nil",
            }));
        }
        let record = RecordSessionRequest {
            task_id: self.task_id.to_string(),
            started_at_epoch_ms: self.started_at_epoch_ms,
            ended_at_epoch_ms: Some(self.ended_at_epoch_ms),
            expected_actual_work_seconds: self.expected_actual_work_seconds,
        };
        match (self.kind, self.expected_estimated_work_seconds) {
            (OfflineOperationKind::Record, None) => {
                prepare_add_actual_work_input(record, now).map(SessionWrite::Record)
            }
            (OfflineOperationKind::Split, Some(estimate)) if estimate >= 0 => {
                prepare_work_slice_input(record, now)
                    .map(|input| SessionWrite::Split(input, estimate))
            }
            (
                OfflineOperationKind::Complete | OfflineOperationKind::CompleteWithoutRecording,
                None,
            ) => prepare_complete_task_input(
                CompleteSessionRequest {
                    task_id: record.task_id,
                    started_at_epoch_ms: record.started_at_epoch_ms,
                    ended_at_epoch_ms: record.ended_at_epoch_ms,
                    expected_actual_work_seconds: record.expected_actual_work_seconds,
                    record_elapsed_seconds: self.kind == OfflineOperationKind::Complete,
                },
                now,
            )
            .map(SessionWrite::Complete),
            _ => {
                return Err(WebReadError::Application(ApplicationError::InvalidInput {
                    field: "expected_estimated_work_seconds",
                    reason: "a nonnegative expected estimate is required only for a split",
                }))
            }
        }
        .map_err(WebReadError::InvalidInput)
    }
}

impl WebService {
    pub fn prepare_offline_at(
        &mut self,
        now: DateTime<Local>,
        active_task_ids: &[Uuid],
    ) -> Result<OfflineBundleDto, WebReadError> {
        let vault_name = self.config.obsidian_vault_name.clone();
        self.run_at(now, |repository, free_time_manager, offset| {
            // A single schedule under the read lock backs both horizons and every date.
            let mut schedule = get_schedule(repository).map_err(WebReadCoreError::Application)?;
            let load = load_from_schedule(repository, free_time_manager, &schedule, now, offset)?;
            let snapshot = build_server_snapshot_from_schedule(
                repository,
                free_time_manager,
                now,
                &schedule,
                offset,
            )?;
            // Match the logical day and work measure subtracted by the snapshot.
            let buffer_date = repository
                .logical_date_time_policy()
                .try_logical_date(repository.get_last_synced_time())
                .map_err(WebReadCoreError::Application)?;
            let dates =
                scheduled_logical_dates(&schedule).map_err(WebReadCoreError::Application)?;
            let mut buffer_work_seconds_by_task = BTreeMap::new();
            for (date, segment) in dates.into_iter().zip(&schedule) {
                if let Some(id) = segment.actual_task_id().filter(|_| date == buffer_date) {
                    let total = buffer_work_seconds_by_task
                        .entry(id.to_string())
                        .or_insert(0_i64);
                    let seconds = segment.scheduled_work_seconds;
                    *total = total.checked_add(seconds).ok_or_else(|| {
                        WebReadOverflowError::new("offline_buffer_work_sum", *total, seconds)
                    })?;
                }
            }
            schedule.sort_by_key(|segment| segment.scheduled_start);
            let mut days = BTreeMap::new();
            let mut rho_days = BTreeMap::new();
            for day in load.band_days.iter().take(7) {
                let rows = build_scheduled_task_rows(
                    repository,
                    free_time_manager,
                    &schedule,
                    day.logical_date,
                    now,
                    offset,
                )?;
                days.insert(day.logical_date.to_string(), rows);
                let history = super::rho_history::build_history(
                    repository,
                    free_time_manager,
                    now,
                    day.logical_date,
                    offset,
                    Some(&schedule),
                )
                .map_err(WebReadCoreError::Application)?;
                rho_days.insert(day.logical_date, history);
            }
            let mut bundle = OfflineBundleDto {
                rho_days,
                snapshot,
                buffer_work_seconds_by_task,
                days,
                load,
                splittable_task_ids: BTreeSet::new(),
                project_names: BTreeMap::new(),
                task_links: BTreeMap::new(),
                obsidian_search_uris: BTreeMap::new(),
                handoff_children: BTreeMap::new(),
            };
            bundle
                .collect_task_metadata(repository, active_task_ids, &vault_name)
                .map_err(|error| {
                    WebReadCoreError::Application(ApplicationError::TaskTree(error))
                })?;
            Ok(bundle)
        })
    }

    pub fn sync_offline_operation_at(
        &mut self,
        now: DateTime<Local>,
        request: OfflineOperationDto,
    ) -> Result<(), WebReadError> {
        let write = request.prepare(now)?;
        self.run_mutation_at(now, |repository, free_time_manager, offset| {
            match repository
                .stage_offline_receipt(request.operation_id, &request)
                .map_err(WebReadCoreError::ReceiptStorage)?
            {
                ReceiptStatus::AlreadyApplied => return Ok(((), false)),
                ReceiptStatus::PayloadConflict => return Err(WebReadCoreError::OfflineConflict),
                ReceiptStatus::New => {}
            }
            match write {
                SessionWrite::Record(input) => add_actual_work(repository, input).map(|_| ()),
                SessionWrite::Split(input, expected_estimate) => {
                    let task = get_task(repository, input.task_id)
                        .map_err(WebReadCoreError::Application)?
                        .ok_or(WebReadCoreError::Application(
                            ApplicationError::TaskNotFound(input.task_id),
                        ))?;
                    if task.estimated_work_seconds != expected_estimate {
                        return Err(WebReadCoreError::OfflineConflict);
                    }
                    apply_work_slice(repository, input, now)
                }
                SessionWrite::Complete(input) => {
                    let exclude_from_duration_statistics =
                        request.kind == OfflineOperationKind::CompleteWithoutRecording;
                    apply_completion(
                        repository,
                        input,
                        exclude_from_duration_statistics,
                        now,
                        free_time_manager,
                        offset,
                    )
                    .map(|_| ())
                }
            }
            .map_err(WebReadCoreError::Application)?;
            Ok(((), true))
        })
    }
}

impl OfflineBundleDto {
    fn collect_task_metadata(
        &mut self,
        repository: &TaskRepository,
        active_task_ids: &[Uuid],
        vault_name: &str,
    ) -> Result<(), TaskTreeError> {
        let saved_ids: BTreeSet<_> = self
            .days
            .values()
            .flatten()
            .filter_map(|row| row.task.task_id.as_deref())
            .collect();
        let active_ids: BTreeSet<_> = active_task_ids.iter().copied().collect();
        // Already running browser sessions may be outside the downloaded dates.
        let mut pending: Vec<_> = repository.get_all_projects().into_iter().cloned().collect();
        while let Some(task) = pending.pop() {
            let children = task.get_children()?;
            let task_id = task.get_id()?;
            let id = task_id.to_string();
            let saved = saved_ids.contains(id.as_str());
            if saved {
                self.project_names
                    .insert(id.clone(), task.root()?.get_name()?);
            }
            if saved || active_ids.contains(&task_id) {
                if let Some(url) = resolve_task_link(&task)?.filter(|url| is_http_task_link(url)) {
                    self.task_links.insert(id.clone(), url);
                }
                self.obsidian_search_uris.insert(
                    id.clone(),
                    make_obsidian_root_task_search_url_with_vault(&task, vault_name)?,
                );
            }
            // Completing a child of a repetition template creates its next occurrence.
            if task.get_status()? != Status::Done && !task.is_repeating_task()? {
                if saved {
                    let mut unfinished = BTreeSet::new();
                    for child in &children {
                        if child.get_status()? != Status::Done {
                            unfinished.insert(child.get_id()?.to_string());
                        }
                    }
                    if !unfinished.is_empty() {
                        self.handoff_children.insert(id.clone(), unfinished);
                    }
                }
                self.splittable_task_ids.insert(id);
            }
            pending.extend(children);
        }
        Ok(())
    }
}
