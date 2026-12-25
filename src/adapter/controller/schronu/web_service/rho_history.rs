use super::{WebReadError, WebService};
use crate::adapter::gateway::free_time_manager::FreeTimeManager;
use crate::application::completed_task_report::list_completed_tasks_on;
use crate::application::daily_capacity::LogicalDateTimePolicyExt;

use crate::application::interface::TaskRepositoryTrait;
use crate::application::schedule_use_case::{get_schedule, ScheduledTaskView};
use crate::application::task_use_case::ApplicationError;
use chrono::{DateTime, Duration, Local, NaiveDate};
use schronu_shared::rho::{RhoCompletion, RhoHistory, RhoPlanSegment, RhoReservation, RhoTaskPlan};
use std::collections::{BTreeMap, HashMap, HashSet};

impl WebService {
    pub fn rho_history_at(
        &mut self,
        now: DateTime<Local>,
        date: NaiveDate,
    ) -> Result<RhoHistory, WebReadError> {
        self.run_at(now, |repository, free_time, offset| {
            build_history(repository, free_time, now, date, offset, None)
                .map_err(super::error::WebReadCoreError::Application)
        })
    }
}

pub(super) fn build_history(
    repository: &dyn TaskRepositoryTrait,
    free_time: &FreeTimeManager,
    now: DateTime<Local>,
    date: NaiveDate,
    offset: i64,
    saved_schedule: Option<&[ScheduledTaskView]>,
) -> Result<RhoHistory, ApplicationError> {
    let policy = repository.logical_date_time_policy();
    let today = policy.try_logical_date(now)?;
    let last_date = today.checked_add_signed(Duration::days(27)).ok_or(
        ApplicationError::LogicalDateOutOfRange {
            operation: "rho_forecast_horizon",
            datetime: now,
        },
    )?;
    if date > last_date {
        return Err(ApplicationError::InvalidInput {
            field: "logical_date",
            reason: "rho forecast is limited to the next 28 logical dates",
        });
    }
    let start = policy.try_logical_date_start(date)?;
    let end = policy.try_logical_date_end(date, offset)?;

    let completed = list_completed_tasks_on(repository, date)?
        .into_iter()
        .map(|task| {
            Ok(RhoCompletion {
                end: task
                    .end_time
                    .expect("completed_at period filter requires end time")
                    .timestamp(),
                actual: task.actual_work_seconds,
                estimate: task.estimated_work_seconds,
                repetitive: super::read_model::has_repetitive_ancestor(repository, task.id)?,
            })
        })
        .collect::<Result<Vec<_>, ApplicationError>>()?;

    let mut history = RhoHistory {
        start: start.timestamp(),
        end: end.timestamp(),
        observed: now.timestamp(),
        today: date == today,
        last_selectable_date: last_date.to_string(),
        forecast: Vec::new(),
        reservations: None,
        completed,
        tasks: BTreeMap::new(),
        one: 0,
        repeat: 0,
        unfinished_count: 0,
        free_minutes: free_time.free_minute_flags(start, end),
    };
    if date >= today {
        let mut online_schedule;
        let schedule = if let Some(sorted) = saved_schedule {
            sorted
        } else {
            online_schedule = get_schedule(repository)?;
            online_schedule.sort_by_key(|segment| segment.scheduled_start);
            &online_schedule
        };
        if history.today {
            add_current_plan(repository, schedule, now, date, &mut history)?;
        } else {
            let until = policy.try_next_logical_date_start(start)?;
            let mut counted = HashSet::new();
            for segment in schedule
                .iter()
                .take_while(|s| s.scheduled_start < until)
                .filter(|s| s.scheduled_end >= start)
            {
                let repetitive = segment.is_projected()
                    || super::read_model::has_repetitive_ancestor(
                        repository,
                        segment.source_task_id(),
                    )?;
                if let Some(plan) =
                    clip_plan(segment, repetitive, start.timestamp(), until.timestamp())
                {
                    add_remaining(&mut history, plan.work, repetitive)?;
                    if let Some(id) = segment.actual_task_id() {
                        let task =
                            history
                                .tasks
                                .entry(id.to_string())
                                .or_insert_with(|| RhoTaskPlan {
                                    work: 0,
                                    repetitive,
                                    segments: Vec::new(),
                                });
                        // The checked class total above bounds each task's share.
                        task.work += plan.work;
                        task.segments.push(history.forecast.len());
                    }
                    history.forecast.push(plan);
                    counted.insert(segment.occurrence);
                }
            }
            history.unfinished_count = counted.len();
        }
        let until = policy.try_next_logical_date_start(start)?;
        let mut reservations = Vec::new();
        for segment in schedule {
            let id = segment.actual_task_id().map(|id| id.to_string());
            let counted = id.as_ref().is_some_and(|id| history.tasks.contains_key(id));
            let fixed = crate::entity::task::fixed_start_applies_to_schedule(
                segment.task.fixed_start,
                segment.task.repetition_interval_days,
            ) && segment
                .task
                .start_time
                .checked_add_signed(Duration::seconds(
                    segment.task.estimated_work_seconds.max(0),
                ))
                .is_some_and(|end| segment.scheduled_start < end);
            if history.today && !counted && !fixed {
                continue;
            }
            let repetitive = segment.is_projected()
                || super::read_model::has_repetitive_ancestor(
                    repository,
                    segment.source_task_id(),
                )?;
            let bounds = if history.today && counted {
                (i64::MIN, i64::MAX)
            } else {
                (start.timestamp(), until.timestamp())
            };
            if let Some(mut plan) = clip_plan(segment, repetitive, bounds.0, bounds.1) {
                if history.today && !counted {
                    // A foreign day's fixed window still blocks this day's work.
                    plan.work = 0;
                }
                reservations.push(RhoReservation {
                    task_id: id,
                    fixed,
                    plan,
                });
            }
        }
        history.reservations = Some(reservations);
    }
    Ok(history)
}

fn add_remaining(
    history: &mut RhoHistory,
    seconds: i64,
    repetitive: bool,
) -> Result<(), ApplicationError> {
    let total = if repetitive {
        &mut history.repeat
    } else {
        &mut history.one
    };
    *total =
        total
            .checked_add(seconds)
            .ok_or(ApplicationError::CompletedReportCalculationOverflow {
                operation: "rho_history_remaining_seconds",
                value: i128::from(*total) + i128::from(seconds),
            })?;
    Ok(())
}

fn add_current_plan(
    repository: &dyn TaskRepositoryTrait,
    schedule: &[ScheduledTaskView],
    now: DateTime<Local>,
    date: NaiveDate,
    history: &mut RhoHistory,
) -> Result<(), ApplicationError> {
    let policy = repository.logical_date_time_policy();
    let mut budgets = HashMap::new();
    for segment in schedule {
        let Some(id) = segment.actual_task_id() else {
            continue;
        };
        if policy.try_logical_date(segment.scheduled_start)? != date || budgets.contains_key(&id) {
            continue;
        }
        let repetitive = super::read_model::has_repetitive_ancestor(repository, id)?;
        let remaining = segment.total_work_seconds.max(0);
        add_remaining(history, remaining, repetitive)?;
        history.tasks.insert(
            id.to_string(),
            RhoTaskPlan {
                work: remaining,
                repetitive,
                segments: Vec::new(),
            },
        );
        budgets.insert(id, (remaining, repetitive));
    }
    history.unfinished_count = budgets.len();
    for segment in schedule {
        let Some(id) = segment.actual_task_id() else {
            continue;
        };
        let Some((budget, repetitive)) = budgets.get_mut(&id) else {
            continue;
        };
        if let Some(mut plan) = clip_plan(segment, *repetitive, now.timestamp(), i64::MAX) {
            plan.work = plan.work.min(*budget);
            *budget -= plan.work;
            if let Some(task) = history.tasks.get_mut(&id.to_string()) {
                task.segments.push(history.forecast.len());
            }
            history.forecast.push(plan);
        }
    }
    Ok(())
}

/// Allocate actual work uniformly across a reservation, preserving integer seconds
/// when its interval is split across logical dates.
fn clip_plan(
    segment: &ScheduledTaskView,
    repetitive: bool,
    from: i64,
    until: i64,
) -> Option<RhoPlanSegment> {
    let start = segment.scheduled_start.timestamp();
    let end = segment.scheduled_end.timestamp();
    let work = segment.scheduled_work_seconds.max(0);
    if start == end {
        return (from <= start && start < until).then_some(RhoPlanSegment {
            start,
            end,
            work,
            repetitive,
        });
    }
    let left = start.max(from);
    let right = end.min(until);
    if left >= right {
        return None;
    }
    let consumed = |time| i128::from(work) * i128::from(time - start) / i128::from(end - start);
    Some(RhoPlanSegment {
        start: left,
        end: right,
        work: (consumed(right) - consumed(left)) as i64,
        repetitive,
    })
}
