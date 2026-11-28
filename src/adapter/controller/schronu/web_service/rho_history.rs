use super::{WebReadError, WebService};
use crate::adapter::gateway::free_time_manager::FreeTimeManager;
use crate::application::completed_task_report::list_completed_tasks_on;
use crate::application::daily_capacity::{
    try_logical_date, try_logical_date_end, try_logical_date_start,
};
use crate::application::interface::TaskRepositoryTrait;
use crate::application::schedule_use_case::get_schedule;
use crate::application::task_use_case::ApplicationError;
use chrono::{DateTime, Local, NaiveDate};
use schronu_shared::rho::{RhoCompletion, RhoHistory};
use std::collections::HashSet;

impl WebService {
    pub fn rho_history_at(
        &mut self,
        now: DateTime<Local>,
        date: NaiveDate,
    ) -> Result<RhoHistory, WebReadError> {
        self.run_at(now, |repository, free_time, offset| {
            build_history(repository, free_time, now, date, offset)
                .map_err(super::error::WebReadCoreError::Application)
        })
    }
}

fn build_history(
    repository: &dyn TaskRepositoryTrait,
    free_time: &FreeTimeManager,
    now: DateTime<Local>,
    date: NaiveDate,
    offset: i64,
) -> Result<RhoHistory, ApplicationError> {
    let today = try_logical_date(now)?;
    if date > today {
        return Err(ApplicationError::InvalidInput {
            field: "logical_date",
            reason: "rho history is unavailable for a future logical date",
        });
    }
    let start = try_logical_date_start(date)?;
    let end = try_logical_date_end(date, offset)?;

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
        completed,
        one: 0,
        repeat: 0,
        unfinished_count: 0,
        free_minutes: free_time.free_minute_flags(start, end),
    };
    if history.today {
        let mut counted = HashSet::new();
        for segment in get_schedule(repository)? {
            let Some(id) = segment.actual_task_id() else {
                continue;
            };
            if try_logical_date(segment.scheduled_start)? != date || !counted.insert(id) {
                continue;
            }
            let total = if super::read_model::has_repetitive_ancestor(repository, id)? {
                &mut history.repeat
            } else {
                &mut history.one
            };
            *total = total
                .checked_add(segment.total_work_seconds)
                .ok_or_else(|| ApplicationError::CompletedReportCalculationOverflow {
                    operation: "rho_history_remaining_seconds",
                    value: i128::from(*total) + i128::from(segment.total_work_seconds),
                })?;
        }
        history.unfinished_count = counted.len();
    }
    Ok(history)
}
