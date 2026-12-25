use super::schedule_source::ScheduleSource;

use crate::application::daily_capacity::LogicalDateTimePolicyExt;
use crate::application::scheduling_instrumentation::{record_schedule, ScheduleEvent};
use crate::application::scheduling_policy::{
    ProjectedTaskMetadata, ScheduleOccurrenceKey, TaskScheduleCandidate,
};
use crate::application::task_use_case::{
    next_repetition_occurrence_times_with_policy, ApplicationError,
};
use crate::entity::datetime::{LogicalDateTimePolicy, DEFAULT_END_OF_DAY_OFFSET_MINUTES};
use crate::entity::task::{RepetitionAnchor, Status, TaskHandle};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate};
use std::cmp::max;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

struct ProjectedInternalIdAllocator {
    used: HashSet<Uuid>,
    next: Option<u128>,
}

impl ProjectedInternalIdAllocator {
    fn new(used: HashSet<Uuid>) -> Self {
        Self {
            used,
            // nil UUIDはTaskHandleのdummy rootが使うため、内部task IDにも割り当てない。
            next: Some(1),
        }
    }

    fn allocate(&mut self) -> Result<Uuid, ApplicationError> {
        loop {
            let value = self.next.ok_or(ApplicationError::InvalidInput {
                field: "projected_occurrence",
                reason: "internal schedule identity space is exhausted",
            })?;
            self.next = value.checked_add(1);
            let candidate = Uuid::from_u128(value);
            if self.used.insert(candidate) {
                return Ok(candidate);
            }
        }
    }
}

pub(super) fn append_projected_repetition_candidates(
    repository: &(impl ScheduleSource + ?Sized),
    candidates: &mut Vec<TaskScheduleCandidate>,
) -> Result<(), ApplicationError> {
    let last_synced_time = repository.now();
    let policy = repository.datetime_policy();
    let horizon_start = policy.try_logical_date(last_synced_time)?;
    let horizon_end = horizon_start.checked_add_signed(Duration::days(28)).ok_or(
        ApplicationError::LogicalDateOutOfRange {
            operation: "repetition_projection_horizon",
            datetime: last_synced_time,
        },
    )?;
    let mut roots = repository.roots();
    let mut persisted_ids = HashSet::new();
    for root in &roots {
        collect_task_ids(root, &mut persisted_ids)?;
    }
    let mut id_allocator = ProjectedInternalIdAllocator::new(persisted_ids);
    let scheduled_ids = candidates
        .iter()
        .map(|candidate| candidate.id)
        .collect::<HashSet<_>>();
    roots.sort_by_key(|root| root.get_id().unwrap_or(Uuid::nil()));
    for root in roots {
        append_projected_repetition_candidates_from_task(
            policy,
            root,
            last_synced_time,
            (horizon_start, horizon_end),
            &scheduled_ids,
            &mut id_allocator,
            candidates,
        )?;
    }
    Ok(())
}

fn collect_task_ids(task: &TaskHandle, ids: &mut HashSet<Uuid>) -> Result<(), ApplicationError> {
    ids.insert(task.get_id().map_err(ApplicationError::TaskTree)?);
    for child in task.get_children().map_err(ApplicationError::TaskTree)? {
        collect_task_ids(&child, ids)?;
    }
    Ok(())
}

fn append_projected_repetition_candidates_from_task(
    policy: LogicalDateTimePolicy,
    task: &TaskHandle,
    last_synced_time: DateTime<Local>,
    horizon: (NaiveDate, NaiveDate),
    scheduled_ids: &HashSet<Uuid>,
    id_allocator: &mut ProjectedInternalIdAllocator,
    candidates: &mut Vec<TaskScheduleCandidate>,
) -> Result<(), ApplicationError> {
    if let Some(interval_days) = task
        .get_repetition_interval_days_opt()
        .map_err(ApplicationError::TaskTree)?
    {
        append_projected_occurrences(
            task,
            interval_days,
            last_synced_time,
            (policy, horizon.0, horizon.1),
            scheduled_ids,
            id_allocator,
            candidates,
        )?;
    }
    for child in task.get_children().map_err(ApplicationError::TaskTree)? {
        append_projected_repetition_candidates_from_task(
            policy,
            &child,
            last_synced_time,
            horizon,
            scheduled_ids,
            id_allocator,
            candidates,
        )?;
    }
    Ok(())
}

fn append_projected_occurrences(
    parent: &TaskHandle,
    interval_days: i64,
    last_synced_time: DateTime<Local>,
    horizon: (LogicalDateTimePolicy, NaiveDate, NaiveDate),
    scheduled_ids: &HashSet<Uuid>,
    id_allocator: &mut ProjectedInternalIdAllocator,
    candidates: &mut Vec<TaskScheduleCandidate>,
) -> Result<(), ApplicationError> {
    let (policy, horizon_start, horizon_end) = horizon;
    if interval_days <= 0 {
        return Err(ApplicationError::InvalidInput {
            field: "repetition_interval_days",
            reason: "must be a positive integer",
        });
    }
    let mut persisted_occurrences = parent
        .get_children()
        .map_err(ApplicationError::TaskTree)?
        .into_iter()
        .filter_map(|child| {
            child
                .get_deadline_time_opt()
                .map(|deadline| deadline.map(|deadline| (deadline, child)))
                .transpose()
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(ApplicationError::TaskTree)?;
    persisted_occurrences
        .sort_by_key(|(deadline, child)| (*deadline, child.get_id().unwrap_or(Uuid::nil())));
    if persisted_occurrences.is_empty() {
        return Ok(());
    }
    let mut persisted_triggers = HashMap::new();
    for (deadline, child) in &persisted_occurrences {
        let id = child.get_id().map_err(ApplicationError::TaskTree)?;
        // 同じ期限の実体回では、生成順に依らない最初の回を起点にする。
        // 完了済みなど予定候補にない実体回へのmissing dependencyは作らない。
        persisted_triggers
            .entry(*deadline)
            .or_insert(scheduled_ids.contains(&id).then_some(id));
    }
    let repetition_anchor = parent
        .get_repetition_anchor()
        .map_err(ApplicationError::TaskTree)?;
    let mut anchors = Vec::new();
    let mut fallback_anchor = None;
    for (deadline, child) in &persisted_occurrences {
        if repetition_anchor == RepetitionAnchor::Completion
            && child
                .get_orig_status()
                .map_err(ApplicationError::TaskTree)?
                == Status::Done
        {
            continue;
        }
        let logical_date = policy.try_logical_date(*deadline)?;
        if logical_date >= horizon_start && logical_date < horizon_end {
            anchors.push((
                *deadline,
                child.get_id().map_err(ApplicationError::TaskTree)?,
            ));
        } else if logical_date < horizon_start {
            fallback_anchor = Some((
                *deadline,
                child.get_id().map_err(ApplicationError::TaskTree)?,
            ));
        }
    }
    if anchors.is_empty() {
        anchors.extend(fallback_anchor);
    }
    if anchors.is_empty() {
        return Ok(());
    }

    let repetition_start_time = parent
        .get_repetition_start_time_opt()
        .map_err(ApplicationError::TaskTree)?
        .ok_or(ApplicationError::InvalidInput {
            field: "repetition_start_time",
            reason: "repeating task must have a start time template",
        })?;
    let repetition_deadline_time = parent
        .get_repetition_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?
        .ok_or(ApplicationError::InvalidInput {
            field: "repetition_deadline_time",
            reason: "repeating task must have a deadline time template",
        })?;
    let days_in_advance = parent
        .get_days_in_advance()
        .map_err(ApplicationError::TaskTree)?;
    let source_task_id = parent.get_id().map_err(ApplicationError::TaskTree)?;
    let name = parent.get_name().map_err(ApplicationError::TaskTree)?;
    let estimate = parent
        .get_estimated_work_seconds()
        .map_err(ApplicationError::TaskTree)?;
    let priority = parent.get_priority().map_err(ApplicationError::TaskTree)?;
    let atomic = parent.get_atomic().map_err(ApplicationError::TaskTree)?;
    let fixed_start = parent
        .get_fixed_start()
        .map_err(ApplicationError::TaskTree)?;
    let category = parent
        .get_project_category_opt()
        .map_err(ApplicationError::TaskTree)?;

    let generation_policy = LogicalDateTimePolicy::with_start_of_day_time(
        parent
            .get_repetition_day_start_time_opt()
            .map_err(ApplicationError::TaskTree)?
            .ok_or(ApplicationError::InvalidInput {
                field: "repetition_day_start_time",
                reason: "required",
            })?,
        DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    );
    let next_occurrence = |anchor, interval_days| {
        record_schedule(ScheduleEvent::ProjectionStep);
        let occurrence = next_repetition_occurrence_times_with_policy(
            generation_policy,
            anchor,
            interval_days,
            repetition_start_time,
            repetition_deadline_time,
            days_in_advance,
        )?;
        if occurrence.deadline_time <= anchor {
            return Err(ApplicationError::InvalidInput {
                field: "repetition_interval_days",
                reason: "projected repetition deadline must advance beyond the previous deadline",
            });
        }
        Ok(occurrence)
    };
    let skipped_deadlines = parent
        .skipped_occurrence_deadlines()
        .map_err(ApplicationError::TaskTree)?;
    let candidate_start = candidates.len();
    let mut generated_deadlines = HashMap::new();
    for (mut anchor, trigger_id) in anchors {
        let mut previous_id = scheduled_ids.contains(&trigger_id).then_some(trigger_id);
        let mut occurrence = next_occurrence(anchor, interval_days)?;
        let first_occurrence_date = policy.try_logical_date(occurrence.deadline_time)?;
        if first_occurrence_date < horizon_start {
            let projection_range_error = || ApplicationError::LogicalDateOutOfRange {
                operation: "repetition_projection_horizon",
                datetime: anchor,
            };
            let distance_days = (horizon_start - first_occurrence_date).num_days();
            let skipped_intervals = distance_days
                .checked_add(
                    interval_days
                        .checked_sub(1)
                        .ok_or_else(projection_range_error)?,
                )
                .and_then(|days| days.checked_div(interval_days))
                .ok_or_else(projection_range_error)?;
            let interval_count = skipped_intervals.checked_add(1).ok_or(
                ApplicationError::LogicalDateOutOfRange {
                    operation: "repetition_projection_horizon",
                    datetime: anchor,
                },
            )?;
            let jump_days = interval_days.checked_mul(interval_count).ok_or(
                ApplicationError::LogicalDateOutOfRange {
                    operation: "repetition_projection_horizon",
                    datetime: anchor,
                },
            )?;
            occurrence = next_occurrence(anchor, jump_days)?;
        }

        loop {
            anchor = occurrence.deadline_time;
            let occurrence_date = policy.try_logical_date(occurrence.deadline_time)?;
            if occurrence_date >= horizon_end {
                break;
            }

            if let Some(trigger) = persisted_triggers.get(&occurrence.deadline_time) {
                previous_id = *trigger;
            } else if let Some(id) = generated_deadlines.get(&occurrence.deadline_time) {
                previous_id = Some(*id);
            } else if occurrence_date >= horizon_start
                && !skipped_deadlines.contains(&occurrence.deadline_time)
            {
                let projected_internal_id = id_allocator.allocate()?;
                generated_deadlines.insert(occurrence.deadline_time, projected_internal_id);
                let projected = TaskHandle::with_identity(
                    &format!(
                        "{}({}/{})",
                        name,
                        occurrence.logical_date.month(),
                        occurrence.logical_date.day()
                    ),
                    projected_internal_id,
                    last_synced_time,
                )
                .map_err(ApplicationError::TaskTree)?;
                projected
                    .set_start_time(occurrence.start_time)
                    .map_err(ApplicationError::TaskTree)?;
                projected
                    .set_deadline_time_opt(Some(occurrence.deadline_time))
                    .map_err(ApplicationError::TaskTree)?;
                projected
                    .set_estimated_work_seconds(estimate)
                    .map_err(ApplicationError::TaskTree)?;
                projected
                    .set_priority(priority)
                    .map_err(ApplicationError::TaskTree)?;
                projected
                    .set_atomic(atomic)
                    .map_err(ApplicationError::TaskTree)?;
                projected
                    .set_fixed_start(fixed_start)
                    .map_err(ApplicationError::TaskTree)?;
                projected
                    .set_project_category_opt(category)
                    .map_err(ApplicationError::TaskTree)?;
                projected
                    .sync_clock(last_synced_time)
                    .map_err(ApplicationError::TaskTree)?;
                candidates.push(TaskScheduleCandidate {
                    id: projected.get_id().map_err(ApplicationError::TaskTree)?,
                    occurrence: ScheduleOccurrenceKey::Projected {
                        source_task_id,
                        deadline: occurrence.deadline_time,
                    },
                    projected_metadata: Some(ProjectedTaskMetadata {
                        repetition_interval_days: interval_days,
                        repetition_start_time,
                        repetition_deadline_time,
                        repetition_anchor,
                        days_in_advance,
                    }),
                    task: projected,
                    first_available_time: max(occurrence.start_time, last_synced_time),
                    priority,
                    rank: 0,
                    deadline_time: Some(occurrence.deadline_time),
                    remaining_seconds: estimate,
                    dependency_ids: previous_id.into_iter().collect(),
                    atomic,
                    fixed_start,
                    fixed_start_time: occurrence.start_time,
                    estimated_work_seconds: estimate,
                });
                previous_id = Some(projected_internal_id);
            }
            occurrence = next_occurrence(anchor, interval_days)?;
        }
    }
    if parent
        .skip_next_occurrence()
        .map_err(ApplicationError::TaskTree)?
    {
        let skipped = candidates[candidate_start..]
            .iter()
            .filter_map(|candidate| candidate.deadline_time)
            .min();
        if let Some(deadline) = skipped {
            let skipped_candidate = candidates[candidate_start..]
                .iter()
                .find(|candidate| candidate.deadline_time == Some(deadline))
                .expect("the earliest projected occurrence exists");
            let skipped_id = skipped_candidate.id;
            let dependencies = skipped_candidate.dependency_ids.clone();
            candidates.retain(|candidate| {
                !matches!(
                    candidate.occurrence,
                    ScheduleOccurrenceKey::Projected { source_task_id: id, deadline: value }
                        if id == source_task_id && value == deadline
                )
            });
            for candidate in &mut candidates[candidate_start..] {
                if candidate.dependency_ids.contains(&skipped_id) {
                    candidate.dependency_ids.retain(|id| *id != skipped_id);
                    candidate.dependency_ids.extend(&dependencies);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projected_internal_id_allocatorは実在idを避け異なる回へ決定的に割り当てる() {
        let reserved = HashSet::from([Uuid::from_u128(1), Uuid::from_u128(3)]);
        let allocate_three = || {
            let mut allocator = ProjectedInternalIdAllocator::new(reserved.clone());
            (0..3)
                .map(|_| allocator.allocate().unwrap())
                .collect::<Vec<_>>()
        };

        let first = allocate_three();
        let second = allocate_three();

        assert_eq!(first, second);
        assert_eq!(
            first,
            [Uuid::from_u128(2), Uuid::from_u128(4), Uuid::from_u128(5)]
        );
        assert_eq!(first.iter().copied().collect::<HashSet<_>>().len(), 3);
        assert!(first.iter().all(|id| !reserved.contains(id)));
    }
}
