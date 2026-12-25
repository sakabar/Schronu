use crate::application::daily_capacity::LogicalDateTimePolicyExt;
use crate::application::daily_capacity::{
    find_defer_time_on_date, find_first_defer_time, find_first_defer_time_from_date,
    find_first_free_defer_time_through,
};
#[cfg(test)]
use crate::application::daily_capacity::{try_logical_date, try_logical_date_start};
use crate::application::interface::{
    FreeTimeManagerTrait, ProjectRegistrationError, TaskRepositoryTrait,
};
pub use crate::application::task_list::{
    list_tasks, list_tasks_page, ListTasksFilter, ListTasksPage, ListTasksPageRequest,
    TaskPeriodField, TaskPeriodFilter, LIST_TASKS_MAX_PAGE_SIZE,
};
use crate::application::task_name;
pub use crate::application::task_view::TaskView;
use crate::entity::datetime::{LogicalDateTimePolicy, DEFAULT_END_OF_DAY_OFFSET_MINUTES};
use crate::entity::task::{
    DurationStatistics, ProjectCategory, RepetitionAnchor, Status, TaskAttr, TaskHandle,
    TaskTreeError,
};
use chrono::{
    DateTime, Datelike, Duration, Local, LocalResult, NaiveDate, NaiveDateTime, NaiveTime,
};
use serde::{Deserialize, Serialize};
use std::cmp::{max, Ordering};
use std::collections::HashSet;
use std::error::Error;
use std::fmt;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeferMode {
    Normal,
    DeadlineLimited,
    RoutinePeriod,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeferTaskPlan {
    pub mode: DeferMode,
    pub requested_pending_until: DateTime<Local>,
    pub effective_pending_until: Option<DateTime<Local>>,
    pub repetition_interval_days: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ApplicationError {
    TaskNotFound(Uuid),
    TaskAlreadyCompleted(Uuid),
    ActualWorkConflict {
        task_id: Uuid,
        expected_actual_work_seconds: i64,
        actual_work_seconds: i64,
    },
    InvalidInput {
        field: &'static str,
        reason: &'static str,
    },
    HasUndoneChildren(Uuid),
    TaskTree(TaskTreeError),
    ProjectRegistration(ProjectRegistrationError),
    AmbiguousLocalDateTime {
        local_datetime: NaiveDateTime,
        earlier: DateTime<Local>,
        later: DateTime<Local>,
    },
    NonexistentLocalDateTime {
        local_datetime: NaiveDateTime,
    },
    LogicalDateOutOfRange {
        operation: &'static str,
        datetime: DateTime<Local>,
    },
    LogicalDateStartOutOfRange {
        date: NaiveDate,
    },
    LogicalDateEndOutOfRange {
        date: NaiveDate,
        end_of_day_offset_minutes: i64,
    },
    ScheduleTimeOutOfRange {
        task_id: Uuid,
        start_time: DateTime<Local>,
        work_seconds: i64,
    },
    RemainingWorkCalculationOverflow {
        task_id: Uuid,
        estimated_work_seconds: i64,
        actual_work_seconds: i64,
    },
    CompletedReportCalculationOverflow {
        operation: &'static str,
        value: i128,
    },
    RoutineLoadCalculationOverflow {
        routine_task_id: Uuid,
    },
    DeferPlanChanged {
        expected: DeferMode,
        actual: Option<DeferMode>,
    },
}

impl fmt::Display for ApplicationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TaskNotFound(task_id) => write!(formatter, "task not found: {task_id}"),
            Self::TaskAlreadyCompleted(task_id) => {
                write!(formatter, "task is already completed: {task_id}")
            }
            Self::ActualWorkConflict {
                task_id,
                expected_actual_work_seconds,
                actual_work_seconds,
            } => write!(
                formatter,
                "actual work conflict: task_id={task_id}, expected_actual_work_seconds={expected_actual_work_seconds}, actual_work_seconds={actual_work_seconds}"
            ),
            Self::InvalidInput { field, reason } => {
                write!(formatter, "invalid input for {field}: {reason}")
            }
            Self::HasUndoneChildren(task_id) => {
                write!(formatter, "task has undone children: {task_id}")
            }
            Self::TaskTree(error) => write!(formatter, "task tree operation failed: {error}"),
            Self::ProjectRegistration(error) => error.fmt(formatter),
            Self::AmbiguousLocalDateTime {
                local_datetime,
                earlier,
                later,
            } => write!(
                formatter,
                "ambiguous local datetime {local_datetime}: {earlier} or {later}"
            ),
            Self::NonexistentLocalDateTime { local_datetime } => {
                write!(formatter, "nonexistent local datetime: {local_datetime}")
            }
            Self::LogicalDateOutOfRange {
                operation,
                datetime,
            } => write!(
                formatter,
                "logical date operation {operation} is outside the supported range: {datetime}"
            ),
            Self::LogicalDateStartOutOfRange { date } => write!(
                formatter,
                "logical date start is outside the supported range: date={date}"
            ),
            Self::LogicalDateEndOutOfRange {
                date,
                end_of_day_offset_minutes,
            } => write!(
                formatter,
                "logical date end is outside the supported range: date={date}, end_of_day_offset_minutes={end_of_day_offset_minutes}"
            ),
            Self::ScheduleTimeOutOfRange {
                task_id,
                start_time,
                work_seconds,
            } => write!(
                formatter,
                "schedule end is outside the supported range: task_id={task_id}, start_time={start_time}, work_seconds={work_seconds}"
            ),
            Self::RemainingWorkCalculationOverflow {
                task_id,
                estimated_work_seconds,
                actual_work_seconds,
            } => write!(
                formatter,
                "remaining work calculation overflow: task_id={task_id}, estimated_work_seconds={estimated_work_seconds}, actual_work_seconds={actual_work_seconds}"
            ),
            Self::CompletedReportCalculationOverflow { operation, value } => write!(
                formatter,
                "completed report calculation overflow: operation={operation}, value={value}"
            ),
            Self::RoutineLoadCalculationOverflow { routine_task_id } => write!(
                formatter,
                "routine load calculation overflow: routine_task_id={routine_task_id}"
            ),
            Self::DeferPlanChanged { expected, actual } => write!(
                formatter,
                "defer plan changed: expected={expected:?}, actual={actual:?}"
            ),
        }
    }
}

impl Error for ApplicationError {}

pub(crate) fn resolve_local_datetime(
    local_datetime: NaiveDateTime,
    result: LocalResult<DateTime<Local>>,
) -> Result<DateTime<Local>, ApplicationError> {
    match result {
        LocalResult::Single(datetime) => Ok(datetime),
        LocalResult::Ambiguous(earlier, later) => Err(ApplicationError::AmbiguousLocalDateTime {
            local_datetime,
            earlier,
            later,
        }),
        LocalResult::None => Err(ApplicationError::NonexistentLocalDateTime { local_datetime }),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskCreationDay {
    Today,
    SevenDaysLater,
}

impl TaskCreationDay {
    pub(crate) fn pending_until_with_policy(
        self,
        now: DateTime<Local>,
        policy: LogicalDateTimePolicy,
    ) -> Result<DateTime<Local>, ApplicationError> {
        let days = match self {
            Self::Today => 0,
            Self::SevenDaysLater => 7,
        };
        let date = policy
            .try_logical_date(now)?
            .checked_add_days(chrono::Days::new(days))
            .ok_or(ApplicationError::LogicalDateOutOfRange {
                operation: "task_creation_logical_date",
                datetime: now,
            })?;
        policy.try_logical_date_start(date)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateTaskInput {
    pub name: String,
    pub estimated_work_seconds: Option<i64>,
    pub pending_until: Option<DateTime<Local>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BreakdownTaskInput {
    pub parent_id: Uuid,
    pub names: Vec<String>,
    pub pending_until: Option<DateTime<Local>>,
}

pub(crate) struct CreateRepetitionInput {
    pub(crate) parent_id: Uuid,
    pub(crate) name: String,
    pub(crate) estimated_work_seconds: i64,
    pub(crate) interval_days: i64,
    pub(crate) start_time: Option<NaiveTime>,
    pub(crate) deadline_time: Option<NaiveTime>,
}

pub(crate) const MAX_BREAKDOWN_TASK_NAMES: usize = 64;

pub struct TaskFactory<'a> {
    now: DateTime<Local>,
    next_id: &'a mut dyn FnMut() -> Uuid,
}

impl<'a> TaskFactory<'a> {
    pub fn new(now: DateTime<Local>, next_id: &'a mut dyn FnMut() -> Uuid) -> Self {
        Self { now, next_id }
    }

    pub fn create_task_attr(&mut self, name: &str) -> TaskAttr {
        TaskAttr::with_identity(name, (self.next_id)(), self.now)
    }

    pub fn create_root_task(&mut self, name: &str) -> Result<TaskHandle, TaskTreeError> {
        TaskHandle::with_identity(name, (self.next_id)(), self.now)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompleteTaskInput {
    pub task_id: Uuid,
    pub finished_at: DateTime<Local>,
    pub additional_actual_work_seconds: i64,
    pub expected_actual_work_seconds: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompleteWorkSliceInput {
    pub task_id: Uuid,
    pub finished_at: DateTime<Local>,
    pub work_seconds: i64,
    pub expected_actual_work_seconds: Option<i64>,
    pub source_started_at: Option<DateTime<Local>>,
}

pub fn complete_work_slice(
    repository: &mut dyn TaskRepositoryTrait,
    input: CompleteWorkSliceInput,
    factory: &mut TaskFactory<'_>,
) -> Result<Uuid, ApplicationError> {
    if input.work_seconds <= 0 {
        return Err(ApplicationError::InvalidInput {
            field: "work_seconds",
            reason: "must be positive",
        });
    }
    let parent = find_task(repository, input.task_id)?;
    if parent.get_status().map_err(ApplicationError::TaskTree)? == Status::Done {
        return Err(ApplicationError::TaskAlreadyCompleted(input.task_id));
    }
    if parent
        .is_repeating_task()
        .map_err(ApplicationError::TaskTree)?
    {
        return Err(ApplicationError::InvalidInput {
            field: "task_id",
            reason: "repeating task cannot be split into a completed work slice",
        });
    }
    let actual = parent
        .get_actual_work_seconds()
        .map_err(ApplicationError::TaskTree)?;
    calculate_updated_actual_work_seconds(
        input.task_id,
        actual,
        input.expected_actual_work_seconds,
        input.work_seconds,
    )?;
    let estimate = parent
        .get_estimated_work_seconds()
        .map_err(ApplicationError::TaskTree)?;
    let slice_estimate = estimate.min(input.work_seconds);
    let remaining_estimate = estimate - slice_estimate;
    let name = format!(
        "{}-{}",
        parent.get_name().map_err(ApplicationError::TaskTree)?,
        input.finished_at.format("%Y%m%d-%H%M")
    );
    if let Some(started_at) = input.source_started_at {
        let prefix = format!(
            "{}-",
            parent.get_name().map_err(ApplicationError::TaskTree)?
        );
        for existing_child in parent.get_children().map_err(ApplicationError::TaskTree)? {
            if existing_child
                .get_status()
                .map_err(ApplicationError::TaskTree)?
                == Status::Done
                && existing_child
                    .get_name()
                    .map_err(ApplicationError::TaskTree)?
                    .starts_with(&prefix)
                && existing_child
                    .get_start_time()
                    .map_err(ApplicationError::TaskTree)?
                    == started_at
            {
                return Err(ApplicationError::InvalidInput {
                    field: "source_started_at",
                    reason: "work slice session was already completed",
                });
            }
        }
    }
    validate_task_name(&name, "name")?;
    let mut child_attr = factory.create_task_attr(&name);
    if let Some(started_at) = input.source_started_at {
        child_attr.set_start_time(started_at);
    }
    child_attr.set_estimated_work_seconds(slice_estimate);
    child_attr.set_actual_work_seconds(input.work_seconds);
    child_attr.set_orig_status(Status::Done);
    child_attr.set_end_time_opt(Some(input.finished_at));
    if let Some(deadline) = parent
        .get_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?
    {
        child_attr
            .set_deadline_time_opt(Some(deadline))
            .map_err(ApplicationError::TaskTree)?;
    }
    ensure_task_ids_available(repository, [*child_attr.get_id()])?;
    parent
        .set_estimated_work_seconds(remaining_estimate)
        .map_err(ApplicationError::TaskTree)?;
    let child = parent
        .create_child(child_attr)
        .map_err(ApplicationError::TaskTree)?;
    child.get_id().map_err(ApplicationError::TaskTree)
}

#[derive(Clone, Debug, PartialEq)]
pub struct AddActualWorkInput {
    pub task_id: Uuid,
    pub additional_actual_work_seconds: i64,
    pub expected_actual_work_seconds: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompleteTaskOutput {
    pub next_focus_task_id: Option<Uuid>,
    pub next_repetition_task_id: Option<Uuid>,
}

pub fn get_focus(
    repository: &mut dyn TaskRepositoryTrait,
) -> Result<Option<TaskView>, ApplicationError> {
    get_focus_excluding(repository, &[])
}

pub fn get_focus_excluding(
    repository: &mut dyn TaskRepositoryTrait,
    excluded_task_ids: &[Uuid],
) -> Result<Option<TaskView>, ApplicationError> {
    repository
        .get_highest_priority_leaf_task_id(excluded_task_ids)
        .map_err(ApplicationError::TaskTree)?
        .map_or(Ok(None), |task_id| get_task(repository, task_id))
}

pub fn get_task(
    repository: &dyn TaskRepositoryTrait,
    task_id: Uuid,
) -> Result<Option<TaskView>, ApplicationError> {
    repository
        .get_by_id(task_id)
        .map_err(ApplicationError::TaskTree)?
        .as_ref()
        .map(|task| TaskView::try_from(task).map_err(ApplicationError::TaskTree))
        .transpose()
}

pub fn create_task(
    repository: &mut dyn TaskRepositoryTrait,
    input: CreateTaskInput,
    factory: &mut TaskFactory<'_>,
) -> Result<Uuid, ApplicationError> {
    validate_task_name(&input.name, "name")?;

    let root_task = factory
        .create_root_task(&input.name)
        .map_err(ApplicationError::TaskTree)?;
    root_task
        .set_priority(5)
        .map_err(ApplicationError::TaskTree)?;

    if let Some(pending_until) = input.pending_until {
        root_task
            .set_pending_until(pending_until)
            .map_err(ApplicationError::TaskTree)?;
        root_task
            .set_orig_status(Status::Pending)
            .map_err(ApplicationError::TaskTree)?;
    }

    if let Some(estimated_work_seconds) = input.estimated_work_seconds {
        root_task
            .set_estimated_work_seconds(validate_estimated_work_seconds(estimated_work_seconds)?)
            .map_err(ApplicationError::TaskTree)?;
    }

    let task_id = root_task.get_id().map_err(ApplicationError::TaskTree)?;
    repository
        .start_new_project(root_task)
        .map_err(ApplicationError::ProjectRegistration)?;
    Ok(task_id)
}

pub(crate) fn create_repetition(
    repository: &dyn TaskRepositoryTrait,
    input: CreateRepetitionInput,
    factory: &mut TaskFactory<'_>,
) -> Result<Vec<Uuid>, ApplicationError> {
    let policy = repository.logical_date_time_policy();
    validate_task_name(&input.name, "name")?;
    let estimate = validate_estimated_work_seconds(input.estimated_work_seconds)?;
    if input.interval_days <= 0 {
        return Err(ApplicationError::InvalidInput {
            field: "repetition_interval_days",
            reason: "must be a positive integer",
        });
    }
    let parent = find_task(repository, input.parent_id)?;
    let now = factory.now;
    let today = policy.try_logical_date(now)?;
    let day_start = policy.try_logical_date_start(today)?.time();
    let start = input.start_time.unwrap_or(day_start);
    let deadline = input
        .deadline_time
        .unwrap_or_else(|| policy.default_deadline_time());
    if (deadline < day_start, deadline) <= (start < day_start, start) {
        return Err(ApplicationError::InvalidInput {
            field: "repetition_deadline_time",
            reason: "must be after the start time within the same Schronu day",
        });
    }
    let period = input.interval_days.max(7);
    let count = (7 / input.interval_days).max(1);
    let mut repetition = factory.create_task_attr(&input.name);
    repetition.set_estimated_work_seconds(estimate);
    repetition
        .set_repetition_interval_days_opt(Some(period))
        .and_then(|()| repetition.set_repetition_day_start_time_opt(Some(day_start)))
        .and_then(|()| repetition.set_repetition_start_time_opt(Some(start)))
        .and_then(|()| repetition.set_repetition_deadline_time_opt(Some(deadline)))
        .map_err(ApplicationError::TaskTree)?;

    let mut children = Vec::new();
    for index in 0..count {
        let date = shift_logical_date(
            today,
            index * input.interval_days,
            "repetition_occurrence_date",
            now,
        )?;
        let start_time =
            policy.try_logical_date_and_time(date, start, "repetition_occurrence_date", now)?;
        let deadline_time =
            policy.try_logical_date_and_time(date, deadline, "repetition_occurrence_date", now)?;
        next_repetition_occurrence_times_with_policy(
            policy,
            deadline_time,
            period,
            start,
            deadline,
            0,
        )?;
        let mut child = factory.create_task_attr(&input.name);
        child.set_start_time(start_time);
        child.set_estimated_work_seconds(estimate);
        child
            .set_deadline_time_opt(Some(deadline_time))
            .map_err(ApplicationError::TaskTree)?;
        TaskAttr::validate_deadline_calculations(
            *child.get_id(),
            Some(deadline_time),
            estimate,
            0,
            "deadline_time",
        )
        .map_err(ApplicationError::TaskTree)?;
        children.push(child);
    }

    let ids = std::iter::once(&repetition)
        .chain(&children)
        .map(|attr| *attr.get_id())
        .collect::<Vec<_>>();
    if let Some(index) = ids.iter().position(Uuid::is_nil) {
        let task_path = if index == 0 {
            input.name
        } else {
            format!("{}/{} (初期回 {})", input.name, input.name, index)
        };
        return Err(ApplicationError::ProjectRegistration(
            ProjectRegistrationError::NilTaskId { task_path },
        ));
    }
    ensure_task_ids_available(repository, ids.iter().copied())?;
    parent
        .create_child_with_children(repetition, children)
        .map_err(ApplicationError::TaskTree)?;
    Ok(ids)
}

pub fn breakdown_task(
    repository: &mut dyn TaskRepositoryTrait,
    input: BreakdownTaskInput,
    factory: &mut TaskFactory<'_>,
) -> Result<Vec<Uuid>, ApplicationError> {
    if input.names.is_empty() {
        return Err(ApplicationError::InvalidInput {
            field: "names",
            reason: "must not be empty",
        });
    }
    if input.names.len() > MAX_BREAKDOWN_TASK_NAMES {
        return Err(ApplicationError::InvalidInput {
            field: "names",
            reason: "must contain at most 64 names",
        });
    }
    for name in &input.names {
        validate_task_name(name, "names")?;
    }

    let parent_task = find_task(repository, input.parent_id)?;
    let inherited_deadline = parent_task
        .get_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?;
    let child_attrs = input
        .names
        .into_iter()
        .map(|name| {
            let mut child_attr = factory.create_task_attr(&name);
            child_attr
                .set_deadline_time_opt(inherited_deadline)
                .map_err(ApplicationError::TaskTree)?;
            TaskAttr::validate_deadline_calculations(
                *child_attr.get_id(),
                inherited_deadline,
                child_attr.get_estimated_work_seconds(),
                child_attr.get_actual_work_seconds(),
                "deadline_time",
            )
            .map_err(ApplicationError::TaskTree)?;
            if let Some(pending_until) = input.pending_until {
                child_attr.set_orig_status(Status::Pending);
                child_attr.set_pending_until(pending_until);
            }
            Ok(child_attr)
        })
        .collect::<Result<Vec<_>, ApplicationError>>()?;
    ensure_task_ids_available(
        repository,
        child_attrs.iter().map(|child_attr| *child_attr.get_id()),
    )?;
    let mut task_ids = Vec::with_capacity(child_attrs.len());
    let mut current_parent = parent_task;

    for child_attr in child_attrs {
        let child_task = current_parent
            .create_child(child_attr)
            .map_err(ApplicationError::TaskTree)?;
        task_ids.push(child_task.get_id().map_err(ApplicationError::TaskTree)?);
        current_parent = child_task;
    }

    Ok(task_ids)
}

pub fn defer_task(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
    pending_until: DateTime<Local>,
) -> Result<(), ApplicationError> {
    let task = find_task(repository, task_id)?;
    pend_task_until(&task, pending_until)
}

pub(super) fn pend_task_until(
    task: &TaskHandle,
    pending_until: DateTime<Local>,
) -> Result<(), ApplicationError> {
    task.set_pending_state(Status::Pending, pending_until)
        .map_err(ApplicationError::TaskTree)
}

pub(crate) fn defer_task_on_date(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
    date: NaiveDate,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<DateTime<Local>, ApplicationError> {
    let policy = repository.logical_date_time_policy();
    let task = find_task(repository, task_id)?;
    let now = repository.get_last_synced_time();
    if date < policy.try_logical_date(now)? {
        return Err(ApplicationError::InvalidInput {
            field: "pending_until_date",
            reason: "must not be before the current logical date",
        });
    }
    let mut start = policy.try_logical_date_start(date)?.max(now);
    let subsecond = start.timestamp_subsec_nanos();
    if subsecond != 0 {
        // Pending times are stored at second precision. Keep the saved time at or after now.
        start = start
            .checked_add_signed(Duration::nanoseconds(1_000_000_000 - i64::from(subsecond)))
            .ok_or(ApplicationError::LogicalDateOutOfRange {
                operation: "defer_date_search_start",
                datetime: start,
            })?;
    }
    let pending_until =
        find_first_defer_time_from_date(date, start, free_time_manager, end_of_day_offset_minutes)?
            .ok_or(ApplicationError::InvalidInput {
                field: "pending_until_date",
                reason: "no free time in the seven logical dates starting on the specified date",
            })?;
    let deadline_limit = task
        .get_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?
        .map(|deadline| deadline_pending_limit(&task, task_id, deadline))
        .transpose()?;
    if deadline_limit.is_some_and(|limit| pending_until > limit) {
        return Err(ApplicationError::InvalidInput {
            field: "pending_until_date",
            reason: "the first free time is after the deadline-based pending limit",
        });
    }
    pend_task_until(&task, pending_until)?;
    task.get_pending_until().map_err(ApplicationError::TaskTree)
}

pub(crate) fn find_defer_time_for_selected_date(
    now: DateTime<Local>,
    selected_logical_date: NaiveDate,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    let policy = free_time_manager.logical_date_time_policy();
    let current_logical_date = policy.try_logical_date(now)?;
    let base_date = max(selected_logical_date, current_logical_date);
    let target_date = base_date
        .succ_opt()
        .ok_or(ApplicationError::LogicalDateStartOutOfRange { date: base_date })?;
    find_first_defer_time(
        policy.try_logical_date_start(target_date)?,
        free_time_manager,
        end_of_day_offset_minutes,
    )
}

pub(crate) fn plan_defer_task(
    repository: &dyn TaskRepositoryTrait,
    task_id: Uuid,
    requested_pending_until: DateTime<Local>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
) -> Result<Option<DeferTaskPlan>, ApplicationError> {
    Ok(prepare_defer_task(
        repository,
        task_id,
        requested_pending_until,
        free_time_manager,
    )?
    .map(|(plan, _)| plan))
}

fn prepare_defer_task(
    repository: &dyn TaskRepositoryTrait,
    task_id: Uuid,
    requested_pending_until: DateTime<Local>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
) -> Result<Option<(DeferTaskPlan, Option<PreparedRoutineDefer>)>, ApplicationError> {
    let task = find_task(repository, task_id)?;
    let plan = classify_defer_task(&task, task_id, requested_pending_until)?;
    if plan.mode == DeferMode::RoutinePeriod {
        return Ok(prepare_routine_defer(&task, task_id, free_time_manager)?
            .map(|routine| (plan, Some(routine))));
    }
    Ok(Some((plan, None)))
}

fn classify_defer_task(
    task: &TaskHandle,
    task_id: Uuid,
    requested_pending_until: DateTime<Local>,
) -> Result<DeferTaskPlan, ApplicationError> {
    let deadline = task
        .get_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?;
    let repetition_interval_days = task
        .parent()
        .map_err(ApplicationError::TaskTree)?
        .map(|parent| {
            parent
                .get_repetition_interval_days_opt()
                .map_err(ApplicationError::TaskTree)
        })
        .transpose()?
        .flatten();

    let Some(deadline) = deadline else {
        return Ok(DeferTaskPlan {
            mode: DeferMode::Normal,
            requested_pending_until,
            effective_pending_until: None,
            repetition_interval_days: None,
        });
    };
    let deadline_limit = deadline_pending_limit(task, task_id, deadline)?;
    if requested_pending_until <= deadline_limit {
        return Ok(DeferTaskPlan {
            mode: DeferMode::Normal,
            requested_pending_until,
            effective_pending_until: None,
            repetition_interval_days: None,
        });
    }
    if let Some(repetition_interval_days) = repetition_interval_days {
        return Ok(DeferTaskPlan {
            mode: DeferMode::RoutinePeriod,
            requested_pending_until,
            effective_pending_until: None,
            repetition_interval_days: Some(repetition_interval_days),
        });
    }
    Ok(DeferTaskPlan {
        mode: DeferMode::DeadlineLimited,
        requested_pending_until,
        effective_pending_until: Some(deadline_limit),
        repetition_interval_days: None,
    })
}

pub(crate) fn execute_defer_task_plan(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
    requested_pending_until: Option<DateTime<Local>>,
    expected_plan: &DeferTaskPlan,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
) -> Result<(), ApplicationError> {
    let plan = requested_pending_until
        .map(|pending_until| {
            prepare_defer_task(repository, task_id, pending_until, free_time_manager)
        })
        .transpose()?
        .flatten();
    let actual = plan.as_ref().map(|(plan, _)| plan.mode);
    let Some((plan, routine)) = plan.filter(|(plan, _)| plan == expected_plan) else {
        return Err(ApplicationError::DeferPlanChanged {
            expected: expected_plan.mode,
            actual,
        });
    };
    match plan.mode {
        DeferMode::Normal => defer_task(repository, task_id, plan.requested_pending_until),
        DeferMode::DeadlineLimited => defer_task(
            repository,
            task_id,
            plan.effective_pending_until
                .expect("deadline-limited plans always have an effective pending time"),
        ),
        DeferMode::RoutinePeriod => apply_routine_defer(
            &find_task(repository, task_id)?,
            routine.expect("routine period plans always have a prepared routine defer"),
        ),
    }
}

pub(super) fn deadline_pending_limit(
    task: &TaskHandle,
    task_id: Uuid,
    deadline: DateTime<Local>,
) -> Result<DateTime<Local>, ApplicationError> {
    let estimated_work_seconds = task
        .get_estimated_work_seconds()
        .map_err(ApplicationError::TaskTree)?;
    LogicalDateTimePolicy::new(DEFAULT_END_OF_DAY_OFFSET_MINUTES)
        .try_deadline_pending_limit(deadline, estimated_work_seconds)
        .map_err(|source| {
            ApplicationError::TaskTree(TaskTreeError::DeadlineCalculation {
                task_id,
                field: "estimated_work_seconds",
                source,
            })
        })
}

pub fn defer_task_by_policy(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
    normal_pending_until: DateTime<Local>,
) -> Result<(), ApplicationError> {
    let policy = repository.logical_date_time_policy();
    let task = find_task(repository, task_id)?;
    let deadline = task
        .get_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?;
    let has_routine_parent =
        if let Some(parent) = task.parent().map_err(ApplicationError::TaskTree)? {
            parent
                .get_repetition_interval_days_opt()
                .map_err(ApplicationError::TaskTree)?
                .is_some()
        } else {
            false
        };

    let should_defer_routine = if has_routine_parent {
        if let Some(deadline) = deadline {
            policy.try_logical_date(deadline)?
                <= policy.try_logical_date(repository.get_last_synced_time())?
        } else {
            false
        }
    } else {
        false
    };

    if should_defer_routine {
        defer_routine_task(repository, task_id)
    } else {
        defer_task(repository, task_id, normal_pending_until)
    }
}

fn validate_additional_actual_work_seconds(
    additional_actual_work_seconds: i64,
) -> Result<(), ApplicationError> {
    if additional_actual_work_seconds < 0 {
        return Err(ApplicationError::InvalidInput {
            field: "additional_actual_work_seconds",
            reason: "must not be negative",
        });
    }
    Ok(())
}

fn calculate_updated_actual_work_seconds(
    task_id: Uuid,
    actual_work_seconds: i64,
    expected_actual_work_seconds: Option<i64>,
    additional_actual_work_seconds: i64,
) -> Result<i64, ApplicationError> {
    if let Some(expected_actual_work_seconds) = expected_actual_work_seconds {
        if actual_work_seconds != expected_actual_work_seconds {
            return Err(ApplicationError::ActualWorkConflict {
                task_id,
                expected_actual_work_seconds,
                actual_work_seconds,
            });
        }
    }

    actual_work_seconds
        .checked_add(additional_actual_work_seconds)
        .ok_or(ApplicationError::InvalidInput {
            field: "additional_actual_work_seconds",
            reason: "actual work seconds overflow",
        })
}

pub fn add_actual_work(
    repository: &mut dyn TaskRepositoryTrait,
    input: AddActualWorkInput,
) -> Result<i64, ApplicationError> {
    validate_additional_actual_work_seconds(input.additional_actual_work_seconds)?;

    let task = find_task(repository, input.task_id)?;
    if task.get_status().map_err(ApplicationError::TaskTree)? == Status::Done {
        return Err(ApplicationError::TaskAlreadyCompleted(input.task_id));
    }

    let actual_work_seconds = task
        .get_actual_work_seconds()
        .map_err(ApplicationError::TaskTree)?;
    let updated_actual_work_seconds = calculate_updated_actual_work_seconds(
        input.task_id,
        actual_work_seconds,
        input.expected_actual_work_seconds,
        input.additional_actual_work_seconds,
    )?;
    task.set_actual_work_seconds(updated_actual_work_seconds)
        .map_err(ApplicationError::TaskTree)?;
    Ok(updated_actual_work_seconds)
}

pub fn defer_routine_task(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
) -> Result<(), ApplicationError> {
    let task = find_task(repository, task_id)?;
    let period = next_routine_period(&task)?;
    task.reschedule_routine_occurrence(period.deadline, period.start, None)
        .map_err(ApplicationError::TaskTree)
}

pub(crate) fn defer_routine_task_at_first_available(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
) -> Result<(), ApplicationError> {
    let task = find_task(repository, task_id)?;
    let routine =
        prepare_routine_defer(&task, task_id, free_time_manager)?
            .ok_or(ApplicationError::InvalidInput {
            field: "busy_time_slot",
            reason:
                "no free time between the next routine start and its deadline-based pending limit",
        })?;
    apply_routine_defer(&task, routine)
}

struct RoutinePeriod {
    deadline: DateTime<Local>,
    start: DateTime<Local>,
}

struct PreparedRoutineDefer {
    period: RoutinePeriod,
    pending_until: DateTime<Local>,
}

fn prepare_routine_defer(
    task: &TaskHandle,
    task_id: Uuid,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
) -> Result<Option<PreparedRoutineDefer>, ApplicationError> {
    let policy = free_time_manager.logical_date_time_policy();
    let period = next_routine_period(task)?;
    let limit = deadline_pending_limit(task, task_id, period.deadline)?;
    let Some(mut pending_until) =
        find_first_free_defer_time_through(period.start, limit, free_time_manager)?
    else {
        return Ok(None);
    };
    if pending_until == period.start {
        // The template start already keeps the task unavailable until it can start.
        let day_start = policy.try_logical_date_start(policy.try_logical_date(period.start)?)?;
        pending_until =
            find_first_free_defer_time_through(day_start, period.start, free_time_manager)?
                .unwrap_or(period.start);
    }
    Ok(Some(PreparedRoutineDefer {
        period,
        pending_until,
    }))
}

fn apply_routine_defer(
    task: &TaskHandle,
    routine: PreparedRoutineDefer,
) -> Result<(), ApplicationError> {
    task.reschedule_routine_occurrence(
        routine.period.deadline,
        routine.period.start,
        Some(routine.pending_until),
    )
    .map_err(ApplicationError::TaskTree)
}

fn next_routine_period(task: &TaskHandle) -> Result<RoutinePeriod, ApplicationError> {
    let orig_deadline_time = task
        .get_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?
        .ok_or(ApplicationError::InvalidInput {
            field: "task_id",
            reason: "task must have a deadline",
        })?;
    let parent_task = task.parent().map_err(ApplicationError::TaskTree)?.ok_or(
        ApplicationError::InvalidInput {
            field: "task_id",
            reason: "task must have a parent",
        },
    )?;
    let repetition_interval_days = parent_task
        .get_repetition_interval_days_opt()
        .map_err(ApplicationError::TaskTree)?
        .ok_or(ApplicationError::InvalidInput {
            field: "task_id",
            reason: "parent task must have a repetition interval",
        })?;
    let policy = LogicalDateTimePolicy::with_start_of_day_time(
        parent_task
            .get_repetition_day_start_time_opt()
            .map_err(ApplicationError::TaskTree)?
            .ok_or(ApplicationError::InvalidInput {
                field: "repetition_day_start_time",
                reason: "required",
            })?,
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    );
    let repetition_deadline_time = parent_task
        .get_repetition_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?;
    let repetition_start_time = parent_task
        .get_repetition_start_time_opt()
        .map_err(ApplicationError::TaskTree)?;
    let orig_start_time = task.get_start_time().map_err(ApplicationError::TaskTree)?;

    let deadline_time = repetition_deadline_time.ok_or(ApplicationError::InvalidInput {
        field: "repetition_deadline_time",
        reason: "repeating task must have a deadline time template",
    })?;
    let start_time = repetition_start_time.ok_or(ApplicationError::InvalidInput {
        field: "repetition_start_time",
        reason: "repeating task must have a start time template",
    })?;
    let new_deadline_time = shift_logical_date_and_time(
        policy,
        orig_deadline_time,
        repetition_interval_days,
        deadline_time,
        "defer_routine_deadline",
    )?;
    let new_start_time = shift_logical_date_and_time(
        policy,
        orig_start_time,
        repetition_interval_days,
        start_time,
        "defer_routine_start",
    )?;

    validate_repetition_window(new_start_time, new_deadline_time)?;
    Ok(RoutinePeriod {
        deadline: new_deadline_time,
        start: new_start_time,
    })
}

pub fn complete_task(
    repository: &mut dyn TaskRepositoryTrait,
    input: CompleteTaskInput,
    factory: &mut TaskFactory<'_>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<CompleteTaskOutput, ApplicationError> {
    complete_task_with_sample_exclusion(
        repository,
        input,
        false,
        factory,
        free_time_manager,
        end_of_day_offset_minutes,
    )
}

pub(crate) fn complete_task_with_sample_exclusion(
    repository: &mut dyn TaskRepositoryTrait,
    input: CompleteTaskInput,
    exclude_from_duration_statistics: bool,
    factory: &mut TaskFactory<'_>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<CompleteTaskOutput, ApplicationError> {
    let task = find_task(repository, input.task_id)?;
    if input.expected_actual_work_seconds.is_some()
        && task.get_status().map_err(ApplicationError::TaskTree)? == Status::Done
    {
        return Err(ApplicationError::TaskAlreadyCompleted(input.task_id));
    }
    if task
        .has_undone_children()
        .map_err(ApplicationError::TaskTree)?
    {
        return Err(ApplicationError::HasUndoneChildren(input.task_id));
    }

    validate_additional_actual_work_seconds(input.additional_actual_work_seconds)?;
    let current_actual_work_seconds = task
        .get_actual_work_seconds()
        .map_err(ApplicationError::TaskTree)?;
    let actual_work_seconds = calculate_updated_actual_work_seconds(
        input.task_id,
        current_actual_work_seconds,
        input.expected_actual_work_seconds,
        input.additional_actual_work_seconds,
    )?;

    let child_pending_until = task
        .get_pending_until()
        .map_err(ApplicationError::TaskTree)?;
    let parent_pending_until = if child_pending_until != DateTime::<Local>::MIN_UTC {
        task.parent()
            .map_err(ApplicationError::TaskTree)?
            .map(|parent| {
                parent
                    .get_pending_until()
                    .map(|until| max(until, child_pending_until))
            })
            .transpose()
            .map_err(ApplicationError::TaskTree)?
    } else {
        None
    };
    let prospective_next_focus_task_id = prospective_next_focus_task_id(&task)?;
    let mut next_repetition_task = prepare_next_repetition_task(
        &task,
        actual_work_seconds,
        input.finished_at,
        exclude_from_duration_statistics,
        factory,
    )?;
    if let Some(prepared) = &mut next_repetition_task {
        ensure_task_ids_available(repository, [prepared.task_id])?;
        prepare_repetition_pending(
            &mut prepared.task_attr,
            repository.get_last_synced_time(),
            free_time_manager,
            end_of_day_offset_minutes,
        )?;
    }
    let next_focus_task_id = if next_repetition_task.is_some() {
        None
    } else {
        prospective_next_focus_task_id
    };

    let next_repetition_task_id = match next_repetition_task {
        Some(prepared) => {
            task.complete_with_next_repetition(
                actual_work_seconds,
                input.finished_at,
                prepared.adjusted_parent_estimated_work_seconds,
                prepared.task_attr,
                prepared.duration_statistics,
                exclude_from_duration_statistics,
                parent_pending_until,
            )
            .map_err(ApplicationError::TaskTree)?;
            Some(prepared.task_id)
        }
        None => {
            task.complete_with_parent_pending(
                actual_work_seconds,
                input.finished_at,
                exclude_from_duration_statistics,
                parent_pending_until,
            )
            .map_err(ApplicationError::TaskTree)?;
            None
        }
    };

    Ok(CompleteTaskOutput {
        next_focus_task_id,
        next_repetition_task_id,
    })
}

fn prepare_repetition_pending(
    task_attr: &mut TaskAttr,
    now: DateTime<Local>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<(), ApplicationError> {
    let policy = free_time_manager.logical_date_time_policy();
    let date = policy.try_logical_date(*task_attr.get_start_time())?;
    let pending_until =
        find_defer_time_on_date(date, now, free_time_manager, end_of_day_offset_minutes)?;
    if let Some(pending_until) = pending_until {
        TaskAttr::validate_deadline_calculations(
            *task_attr.get_id(),
            *task_attr.get_deadline_time_opt(),
            task_attr.get_estimated_work_seconds(),
            task_attr.get_actual_work_seconds(),
            "pending_until",
        )
        .map_err(ApplicationError::TaskTree)?;
        task_attr.set_pending_until(pending_until);
        task_attr.set_orig_status(Status::Pending);
    }
    Ok(())
}

fn prospective_next_focus_task_id(task: &TaskHandle) -> Result<Option<Uuid>, ApplicationError> {
    if !task
        .all_sibling_tasks_are_all_done()
        .map_err(ApplicationError::TaskTree)?
    {
        return Ok(None);
    }

    task.parent()
        .map_err(ApplicationError::TaskTree)?
        .map(|parent| parent.get_id())
        .transpose()
        .map_err(ApplicationError::TaskTree)
}

pub(crate) fn rename_task(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
    name: &str,
) -> Result<(), ApplicationError> {
    validate_task_name(name, "name")?;
    find_task(repository, task_id)?
        .set_name(name)
        .map_err(ApplicationError::TaskTree)
}

pub fn set_estimate(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
    estimated_work_seconds: i64,
) -> Result<(), ApplicationError> {
    let estimated_work_seconds = validate_estimated_work_seconds(estimated_work_seconds)?;
    let task = find_task(repository, task_id)?;
    task.set_estimated_work_seconds(estimated_work_seconds)
        .map_err(ApplicationError::TaskTree)?;
    Ok(())
}

pub fn set_actual_work(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
    actual_work_seconds: i64,
) -> Result<(), ApplicationError> {
    if actual_work_seconds < 0 {
        return Err(ApplicationError::InvalidInput {
            field: "actual_work_seconds",
            reason: "must not be negative",
        });
    }
    let task = find_task(repository, task_id)?;
    task.set_actual_work_seconds(actual_work_seconds)
        .map_err(ApplicationError::TaskTree)?;
    Ok(())
}

pub(crate) fn find_repetition_duration_update_target(
    repository: &dyn TaskRepositoryTrait,
    task_id: Uuid,
    field: &'static str,
) -> Result<TaskHandle, ApplicationError> {
    let task = find_task(repository, task_id)?;
    if !task
        .is_repeating_task()
        .map_err(ApplicationError::TaskTree)?
    {
        return Err(ApplicationError::InvalidInput {
            field,
            reason: "requires repetition_interval_days on the target",
        });
    }
    Ok(task)
}

pub fn set_deadline(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
    deadline_time: Option<DateTime<Local>>,
) -> Result<(), ApplicationError> {
    let task = find_task(repository, task_id)?;
    match deadline_time {
        Some(deadline_time) => task
            .set_deadline_time_opt(Some(deadline_time))
            .map_err(ApplicationError::TaskTree)?,
        None => task
            .unset_deadline_time_opt()
            .map_err(ApplicationError::TaskTree)?,
    }
    Ok(())
}

pub fn set_category(
    repository: &mut dyn TaskRepositoryTrait,
    task_id: Uuid,
    project_category: Option<ProjectCategory>,
) -> Result<(), ApplicationError> {
    let task = find_task(repository, task_id)?;
    task.set_project_category_opt(project_category)
        .map_err(ApplicationError::TaskTree)?;
    Ok(())
}

fn find_task(
    repository: &dyn TaskRepositoryTrait,
    task_id: Uuid,
) -> Result<TaskHandle, ApplicationError> {
    repository
        .get_by_id(task_id)
        .map_err(ApplicationError::TaskTree)?
        .ok_or(ApplicationError::TaskNotFound(task_id))
}

fn ensure_task_ids_available(
    repository: &dyn TaskRepositoryTrait,
    task_ids: impl IntoIterator<Item = Uuid>,
) -> Result<(), ApplicationError> {
    let mut generated_ids = HashSet::new();
    for task_id in task_ids {
        let already_exists = repository
            .get_by_id(task_id)
            .map_err(ApplicationError::TaskTree)?
            .is_some();
        if already_exists || !generated_ids.insert(task_id) {
            return Err(ApplicationError::ProjectRegistration(
                ProjectRegistrationError::DuplicateTaskId(task_id),
            ));
        }
    }
    Ok(())
}

pub fn validate_task_name(name: &str, field: &'static str) -> Result<(), ApplicationError> {
    task_name::validate(name).map_err(|violation| ApplicationError::InvalidInput {
        field,
        reason: violation.reason(),
    })
}

fn validate_estimated_work_seconds(seconds: i64) -> Result<i64, ApplicationError> {
    if seconds < 0 {
        return Err(ApplicationError::InvalidInput {
            field: "estimated_work_seconds",
            reason: "must not be negative",
        });
    }
    Ok(seconds)
}

pub fn estimated_work_seconds_from_minutes(minutes: i64) -> Result<i64, ApplicationError> {
    if minutes < 0 {
        return Err(ApplicationError::InvalidInput {
            field: "estimated_work_minutes",
            reason: "must not be negative",
        });
    }

    minutes
        .checked_mul(60)
        .ok_or(ApplicationError::InvalidInput {
            field: "estimated_work_minutes",
            reason: "seconds conversion overflow",
        })
}

#[cfg(test)]
fn create_next_repetition_task(
    task: &TaskHandle,
    finished_at: DateTime<Local>,
    factory: &mut TaskFactory<'_>,
) -> Result<Option<Uuid>, ApplicationError> {
    let actual_work_seconds = task
        .get_actual_work_seconds()
        .map_err(ApplicationError::TaskTree)?;
    let prepared =
        prepare_next_repetition_task(task, actual_work_seconds, finished_at, false, factory)?;
    let Some(prepared) = prepared else {
        return Ok(None);
    };
    let task_id = prepared.task_id;
    task.complete_with_next_repetition(
        actual_work_seconds,
        finished_at,
        prepared.adjusted_parent_estimated_work_seconds,
        prepared.task_attr,
        prepared.duration_statistics,
        false,
        None,
    )
    .map_err(ApplicationError::TaskTree)?;
    Ok(Some(task_id))
}

struct PreparedRepetitionTask {
    task_attr: TaskAttr,
    task_id: Uuid,
    adjusted_parent_estimated_work_seconds: i64,
    duration_statistics: Option<DurationStatistics>,
}

fn prepare_next_repetition_task(
    task: &TaskHandle,
    actual_work_seconds: i64,
    finished_at: DateTime<Local>,
    exclude_from_duration_statistics: bool,
    factory: &mut TaskFactory<'_>,
) -> Result<Option<PreparedRepetitionTask>, ApplicationError> {
    let Some(parent_task) = task.parent().map_err(ApplicationError::TaskTree)? else {
        return Ok(None);
    };
    if parent_task
        .get_repetition_interval_days_opt()
        .map_err(ApplicationError::TaskTree)?
        .is_none()
    {
        return Ok(None);
    }

    let original_parent_estimated_work_seconds = parent_task
        .get_estimated_work_seconds()
        .map_err(ApplicationError::TaskTree)?;
    let (adjusted_parent_estimated_work_seconds, duration_statistics) = if parent_task
        .repetition_duration_updates_enabled()
        .map_err(ApplicationError::TaskTree)?
    {
        let subtree = accounted_subtree_work(task, Some(actual_work_seconds))?;
        let duration_statistics = if !exclude_from_duration_statistics
            && !subtree.duration_statistics_excluded
            && subtree.work_seconds > 0
            && task.get_status().map_err(ApplicationError::TaskTree)? != Status::Done
        {
            Some(
                parent_task
                    .duration_statistics()
                    .map_err(ApplicationError::TaskTree)?
                    .with_sample(subtree.work_seconds)
                    .map_err(|reason| ApplicationError::InvalidInput {
                        field: "duration_statistics",
                        reason,
                    })?,
            )
        } else {
            None
        };
        (
            adjusted_repetition_estimate(
                original_parent_estimated_work_seconds,
                subtree.work_seconds,
            )?,
            duration_statistics,
        )
    } else {
        (original_parent_estimated_work_seconds, None)
    };
    let task_attr = build_next_repetition_task_attr(
        task,
        &parent_task,
        finished_at,
        adjusted_parent_estimated_work_seconds,
        factory,
    )?;
    let task_id = *task_attr.get_id();
    Ok(Some(PreparedRepetitionTask {
        task_attr,
        task_id,
        adjusted_parent_estimated_work_seconds,
        duration_statistics,
    }))
}

pub(crate) fn recurring_occurrence_source(
    task: &TaskHandle,
) -> Result<Option<TaskHandle>, ApplicationError> {
    let Some(parent) = task.parent().map_err(ApplicationError::TaskTree)? else {
        return Ok(None);
    };
    let is_occurrence = parent
        .is_repeating_task()
        .map_err(ApplicationError::TaskTree)?
        && !task
            .is_repeating_task()
            .map_err(ApplicationError::TaskTree)?;
    Ok(is_occurrence.then_some(parent))
}

/// Compare a recurring occurrence's projected completion sample with its history.
pub(crate) fn estimate_success_percentage(
    task: &TaskHandle,
) -> Result<Option<u8>, ApplicationError> {
    let Some(parent) = recurring_occurrence_source(task)? else {
        return Ok(None);
    };
    let (count, mean, m2) = parent
        .duration_statistics()
        .map_err(ApplicationError::TaskTree)?
        .values();
    if count < 2 {
        return Ok(None);
    }
    let estimate = task
        .get_estimated_work_seconds()
        .map_err(ApplicationError::TaskTree)?;
    if task
        .get_actual_work_seconds()
        .map_err(ApplicationError::TaskTree)?
        > estimate
    {
        return Ok(Some(0));
    }
    let threshold = accounted_subtree_work(task, Some(estimate))?.work_seconds as f64;
    if m2 == 0.0 {
        return Ok(Some(if mean <= threshold { 100 } else { 0 }));
    }
    let scale = (m2 / (count - 1) as f64).sqrt() * std::f64::consts::SQRT_2;
    Ok(Some(
        (50.0 * libm::erfc((mean - threshold) / scale)).round() as u8,
    ))
}

struct AccountedSubtreeWork {
    work_seconds: i64,
    duration_statistics_excluded: bool,
}

fn accounted_subtree_work(
    task: &TaskHandle,
    actual_work_seconds_override: Option<i64>,
) -> Result<AccountedSubtreeWork, ApplicationError> {
    let actual_work_seconds = match actual_work_seconds_override {
        Some(actual_work_seconds) => actual_work_seconds,
        None => task
            .get_actual_work_seconds()
            .map_err(ApplicationError::TaskTree)?,
    };
    let own_accounted_work_seconds = if actual_work_seconds > 0 {
        actual_work_seconds
    } else {
        task.get_estimated_work_seconds()
            .map_err(ApplicationError::TaskTree)?
    };

    let mut total = AccountedSubtreeWork {
        work_seconds: own_accounted_work_seconds,
        duration_statistics_excluded: task
            .duration_statistics_excluded()
            .map_err(ApplicationError::TaskTree)?,
    };
    for child in task.get_children().map_err(ApplicationError::TaskTree)? {
        let child = accounted_subtree_work(&child, None)?;
        total.work_seconds = total.work_seconds.checked_add(child.work_seconds).ok_or(
            ApplicationError::InvalidInput {
                field: "actual_work_seconds",
                reason: "subtree accounted work overflow",
            },
        )?;
        total.duration_statistics_excluded |= child.duration_statistics_excluded;
    }
    Ok(total)
}

fn adjusted_repetition_estimate(
    original_estimated_seconds: i64,
    actual_work_seconds: i64,
) -> Result<i64, ApplicationError> {
    if actual_work_seconds <= 0 {
        return Ok(original_estimated_seconds);
    }

    let overflow_error = || ApplicationError::InvalidInput {
        field: "estimated_work_seconds",
        reason: "repetition estimate adjustment overflow",
    };
    let difference = actual_work_seconds
        .checked_sub(original_estimated_seconds)
        .ok_or_else(overflow_error)?;
    let adjusted_estimated_seconds = match difference.cmp(&0) {
        Ordering::Greater => difference
            .checked_mul(3)
            .map(|weighted_difference| weighted_difference / 4)
            .and_then(|adjustment| original_estimated_seconds.checked_add(adjustment))
            .ok_or_else(overflow_error)?,
        Ordering::Less => original_estimated_seconds
            .checked_add(difference / 4)
            .map(|adjusted| max(60, adjusted))
            .ok_or_else(overflow_error)?,
        Ordering::Equal => original_estimated_seconds,
    };
    Ok(adjusted_estimated_seconds)
}

fn shift_logical_date(
    date: NaiveDate,
    days: i64,
    operation: &'static str,
    reference: DateTime<Local>,
) -> Result<NaiveDate, ApplicationError> {
    Duration::try_days(days)
        .and_then(|duration| date.checked_add_signed(duration))
        .ok_or(ApplicationError::LogicalDateOutOfRange {
            operation,
            datetime: reference,
        })
}

fn shift_logical_date_and_time(
    policy: LogicalDateTimePolicy,
    base_datetime: DateTime<Local>,
    days: i64,
    time: NaiveTime,
    operation: &'static str,
) -> Result<DateTime<Local>, ApplicationError> {
    let date = shift_logical_date(
        policy.try_logical_date(base_datetime)?,
        days,
        operation,
        base_datetime,
    )?;
    policy.try_logical_date_and_time(date, time, operation, base_datetime)
}

pub(crate) struct RepetitionOccurrenceTimes {
    pub(crate) logical_date: NaiveDate,
    pub(crate) start_time: DateTime<Local>,
    pub(crate) deadline_time: DateTime<Local>,
}

fn validate_repetition_window(
    start: DateTime<Local>,
    deadline: DateTime<Local>,
) -> Result<(), ApplicationError> {
    if deadline <= start {
        return Err(ApplicationError::InvalidInput {
            field: "repetition_deadline_time",
            reason: "must be after the start time using the stored repetition day boundary",
        });
    }
    Ok(())
}

pub(crate) fn next_repetition_occurrence_times_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    occurrence_anchor: DateTime<Local>,
    repetition_interval_days: i64,
    repetition_start_time: NaiveTime,
    repetition_deadline_time: NaiveTime,
    days_in_advance: i64,
) -> Result<RepetitionOccurrenceTimes, ApplicationError> {
    let logical_date = shift_logical_date(
        policy.try_logical_date(occurrence_anchor)?,
        repetition_interval_days,
        "repetition_occurrence_date",
        occurrence_anchor,
    )?;
    let start_operation = "repetition_start_time";
    let start_offset_days =
        days_in_advance
            .checked_neg()
            .ok_or(ApplicationError::LogicalDateOutOfRange {
                operation: start_operation,
                datetime: occurrence_anchor,
            })?;
    let start_date = shift_logical_date(
        logical_date,
        start_offset_days,
        start_operation,
        occurrence_anchor,
    )?;
    let task_start_time = policy.try_logical_date_and_time(
        start_date,
        repetition_start_time,
        start_operation,
        occurrence_anchor,
    )?;
    let deadline_time = policy.try_logical_date_and_time(
        logical_date,
        repetition_deadline_time,
        "repetition_deadline_time",
        occurrence_anchor,
    )?;
    validate_repetition_window(task_start_time, deadline_time)?;
    Ok(RepetitionOccurrenceTimes {
        logical_date,
        start_time: task_start_time,
        deadline_time,
    })
}

/// Select the next generated occurrence while keeping the recurrence time templates.
fn next_unskipped_repetition_occurrence_times(
    source: &TaskHandle,
    anchor: DateTime<Local>,
) -> Result<RepetitionOccurrenceTimes, ApplicationError> {
    let policy = LogicalDateTimePolicy::with_start_of_day_time(
        source
            .get_repetition_day_start_time_opt()
            .map_err(ApplicationError::TaskTree)?
            .ok_or(ApplicationError::InvalidInput {
                field: "repetition_day_start_time",
                reason: "required",
            })?,
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    );
    let interval = source
        .get_repetition_interval_days_opt()
        .map_err(ApplicationError::TaskTree)?
        .filter(|days| *days > 0)
        .ok_or(ApplicationError::InvalidInput {
            field: "repetition_interval_days",
            reason: "must be a positive integer",
        })?;
    let start = source
        .get_repetition_start_time_opt()
        .map_err(ApplicationError::TaskTree)?
        .ok_or(ApplicationError::InvalidInput {
            field: "repetition_start_time",
            reason: "required",
        })?;
    let deadline = source
        .get_repetition_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?
        .ok_or(ApplicationError::InvalidInput {
            field: "repetition_deadline_time",
            reason: "required",
        })?;
    let advance = source
        .get_days_in_advance()
        .map_err(ApplicationError::TaskTree)?;
    let mut occurrence = next_repetition_occurrence_times_with_policy(
        policy, anchor, interval, start, deadline, advance,
    )?;
    if source
        .skip_next_occurrence()
        .map_err(ApplicationError::TaskTree)?
    {
        occurrence = next_repetition_occurrence_times_with_policy(
            policy,
            occurrence.deadline_time,
            interval,
            start,
            deadline,
            advance,
        )?;
    }
    let skipped = source
        .skipped_occurrence_deadlines()
        .map_err(ApplicationError::TaskTree)?;
    while skipped.contains(&occurrence.deadline_time) {
        occurrence = next_repetition_occurrence_times_with_policy(
            policy,
            occurrence.deadline_time,
            interval,
            start,
            deadline,
            advance,
        )?;
    }
    Ok(occurrence)
}

fn build_next_repetition_task_attr(
    task: &TaskHandle,
    parent_task: &TaskHandle,
    finished_at: DateTime<Local>,
    adjusted_parent_estimated_work_seconds: i64,
    factory: &mut TaskFactory<'_>,
) -> Result<TaskAttr, ApplicationError> {
    let occurrence_anchor = match parent_task
        .get_repetition_anchor()
        .map_err(ApplicationError::TaskTree)?
    {
        RepetitionAnchor::Deadline => task
            .get_deadline_time_opt()
            .map_err(ApplicationError::TaskTree)?
            .unwrap_or(finished_at),
        RepetitionAnchor::Completion => finished_at,
    };
    let parent_name = parent_task.get_name().map_err(ApplicationError::TaskTree)?;
    let parent_atomic = parent_task
        .get_atomic()
        .map_err(ApplicationError::TaskTree)?;
    let parent_fixed_start = parent_task
        .get_fixed_start()
        .map_err(ApplicationError::TaskTree)?;

    let occurrence_times =
        next_unskipped_repetition_occurrence_times(parent_task, occurrence_anchor)?;

    let mut new_task_attr = factory.create_task_attr(&format!(
        "{}({}/{})",
        parent_name,
        occurrence_times.logical_date.month(),
        occurrence_times.logical_date.day()
    ));
    new_task_attr.set_start_time(occurrence_times.start_time);
    new_task_attr
        .set_deadline_time_opt(Some(occurrence_times.deadline_time))
        .map_err(ApplicationError::TaskTree)?;
    new_task_attr.set_estimated_work_seconds(adjusted_parent_estimated_work_seconds);
    new_task_attr.set_atomic(parent_atomic);
    new_task_attr.set_fixed_start(parent_fixed_start);
    Ok(new_task_attr)
}

#[cfg(test)]
#[path = "task_use_case_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "task_use_case_timezone_tests.rs"]
mod timezone_tests;

#[cfg(test)]
#[path = "repetition_pending_tests.rs"]
mod repetition_pending_tests;

#[cfg(test)]
#[path = "day_start_tests.rs"]
mod day_start_tests;
