use super::daily_capacity::{
    calculate_free_time_minutes_for_logical_date_with_end_of_day_offset_minutes,
    END_OF_DAY_OFFSET_MINUTES,
};
use super::interface::{FreeTimeManagerTrait, TaskRepositoryTrait};
use super::schedule_source::ScheduleSource;
use super::schedule_use_case::{
    get_schedule_with_first_available_time_overrides, get_schedule_with_task_first_available_time,
    ScheduledTaskView,
};
use super::scheduling_instrumentation::{record_pack, PackEvent};
use super::task_use_case::ApplicationError;
use crate::application::daily_capacity::LogicalDateTimePolicyExt;
use crate::entity::task::Status;
use chrono::{DateTime, Duration, Local, NaiveDate};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub(crate) mod fill_leeway;

const PACK_TARGET_DAYS: i64 = 7;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackedTask {
    pub task_id: Uuid,
    pub name: String,
    pub priority: i64,
    pub source_date: NaiveDate,
    pub target_date: NaiveDate,
    pub work_seconds: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkippedTask {
    pub task_id: Uuid,
    pub name: String,
    pub priority: i64,
    pub required_work_seconds: i64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PackResult {
    pub packed_tasks: Vec<PackedTask>,
    pub skipped_tasks: Vec<SkippedTask>,
}

#[derive(Clone)]
struct PackCandidate {
    task_id: Uuid,
    name: String,
    priority: i64,
    planned_start: DateTime<Local>,
    work_seconds: i64,
}

#[derive(Clone, Copy)]
struct PackTargetDay {
    date: NaiveDate,
    end: DateTime<Local>,
}

#[derive(Clone, Copy)]
struct PlacementRequest {
    task_id: Uuid,
    work_seconds: i64,
    atomic: bool,
}

pub fn pack_tasks(
    repository: &dyn TaskRepositoryTrait,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
) -> Result<PackResult, ApplicationError> {
    pack_tasks_with_end_of_day_offset_minutes(
        repository,
        free_time_manager,
        END_OF_DAY_OFFSET_MINUTES,
    )
}

pub fn pack_tasks_with_end_of_day_offset_minutes(
    repository: &dyn TaskRepositoryTrait,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<PackResult, ApplicationError> {
    let last = default_last_date_with_policy(
        repository.logical_date_time_policy(),
        repository.get_last_synced_time(),
    )?;
    let plan = fill_leeway::plan(
        repository,
        free_time_manager,
        last,
        end_of_day_offset_minutes,
    )?;
    fill_leeway::apply(repository, &plan)?;
    Ok(PackResult {
        packed_tasks: plan.moves,
        skipped_tasks: plan.skipped,
    })
}

pub(crate) fn default_last_date_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    now: DateTime<Local>,
) -> Result<NaiveDate, ApplicationError> {
    policy
        .try_logical_date(now)?
        .checked_add_signed(Duration::days(PACK_TARGET_DAYS - 1))
        .ok_or(ApplicationError::LogicalDateOutOfRange {
            operation: "pack_target_dates",
            datetime: now,
        })
}

fn find_placement_start(
    repository: &(impl ScheduleSource + ?Sized),
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    first_available_time: DateTime<Local>,
    target_day: PackTargetDay,
    no_atomic_window: &mut HashSet<Uuid>,
    request: PlacementRequest,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    let target_end = target_day.end;
    let mut trial_time = first_available_time.max(repository.now());

    while trial_time + Duration::seconds(request.work_seconds) <= target_end {
        if request.atomic {
            let Some(next_free_time) = find_next_continuous_free_time(
                free_time_manager,
                trial_time,
                target_end,
                request.work_seconds,
            ) else {
                if trial_time == first_available_time {
                    no_atomic_window.insert(request.task_id);
                }
                return Ok(None);
            };
            trial_time = next_free_time;
        }
        record_pack(PackEvent::PlacementTrial);
        let schedule =
            get_schedule_with_task_first_available_time(repository, request.task_id, trial_time)?;
        let task_segments = schedule
            .iter()
            .filter(|scheduled| scheduled.actual_task_id() == Some(request.task_id))
            .collect::<Vec<_>>();

        if placement_fits_target_day(
            &task_segments,
            target_day,
            request.work_seconds,
            request.atomic,
            free_time_manager,
        )? {
            return Ok(task_segments
                .first()
                .map(|scheduled| scheduled.scheduled_start));
        }

        if !request.atomic {
            return Ok(None);
        }
        let next_trial_time =
            task_segments
                .first()
                .map_or(trial_time + Duration::minutes(1), |scheduled| {
                    (trial_time + Duration::minutes(1))
                        .max(scheduled.scheduled_start + Duration::minutes(1))
                });
        record_pack(PackEvent::CursorMinuteAdvance(
            (next_trial_time - trial_time).num_minutes().max(0) as usize,
        ));
        trial_time = next_trial_time;
    }

    Ok(None)
}

fn find_next_continuous_free_time(
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    mut cursor: DateTime<Local>,
    target_end: DateTime<Local>,
    work_seconds: i64,
) -> Option<DateTime<Local>> {
    let required_minutes = (work_seconds + 59) / 60;
    let check_duration = Duration::minutes(required_minutes);

    while cursor + check_duration <= target_end {
        if free_time_manager.get_free_minutes(&cursor, &(cursor + check_duration))
            >= required_minutes
        {
            return Some(cursor);
        }
        cursor += Duration::minutes(1);
        record_pack(PackEvent::CursorMinuteAdvance(1));
    }

    None
}

fn collect_candidates<'a>(
    schedule: impl IntoIterator<Item = &'a ScheduledTaskView>,
    target_dates: &[NaiveDate],
) -> Result<Vec<PackCandidate>, ApplicationError> {
    let mut seen_ids = HashSet::new();
    let mut candidates = Vec::new();
    for scheduled in schedule {
        let Some(task_id) = scheduled.actual_task_id() else {
            continue;
        };
        if !seen_ids.insert(task_id) {
            continue;
        }
        if scheduled.task.status != Status::Pending
            || scheduled.task.is_on_other_side
            || scheduled.total_work_seconds <= 0
        {
            continue;
        }
        let scheduled_date = scheduled
            .logical_date_time_policy
            .try_logical_date(scheduled.scheduled_start)?;
        let task_start_date = scheduled
            .logical_date_time_policy
            .try_logical_date(scheduled.task.start_time)?;
        if target_dates
            .iter()
            .any(|target_date| *target_date < scheduled_date && task_start_date <= *target_date)
        {
            candidates.push(PackCandidate {
                task_id,
                name: scheduled.task.name.clone(),
                priority: scheduled.task.priority,
                planned_start: scheduled.scheduled_start,
                work_seconds: scheduled.total_work_seconds,
            });
        }
    }
    Ok(candidates)
}

fn placement_fits_target_day(
    task_segments: &[&ScheduledTaskView],
    target_day: PackTargetDay,
    work_seconds: i64,
    atomic: bool,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
) -> Result<bool, ApplicationError> {
    let target_end = target_day.end;
    let scheduled_dates = task_segments
        .iter()
        .map(|scheduled| {
            scheduled
                .logical_date_time_policy
                .try_logical_date(scheduled.scheduled_start)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let fits_in_day = !task_segments.is_empty()
        && task_segments
            .iter()
            .zip(scheduled_dates)
            .all(|(scheduled, scheduled_date)| {
                scheduled_date == target_day.date && scheduled.scheduled_end <= target_end
            })
        && task_segments
            .iter()
            .map(|scheduled| scheduled.scheduled_work_seconds)
            .sum::<i64>()
            == work_seconds;

    if !fits_in_day || !atomic || task_segments.len() != 1 {
        return Ok(fits_in_day && !atomic);
    }

    let scheduled = task_segments[0];
    let required_minutes = (work_seconds + 59) / 60;
    let free_time_check_end = scheduled.scheduled_start + Duration::minutes(required_minutes);
    Ok(
        free_time_manager.get_free_minutes(&scheduled.scheduled_start, &free_time_check_end)
            >= required_minutes,
    )
}

#[cfg(test)]
#[path = "pack_use_case_tests.rs"]
mod tests;
