use super::interface::TaskRepositoryTrait;
use super::schedule_use_case::{ScheduleOccurrenceKey, ScheduledTaskView};
use super::task_use_case::ApplicationError;
use crate::entity::task::{RepetitionAnchor, TaskHandle};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepetitionSkipSource {
    pub source_task_id: String,
    pub source_name: String,
    pub generation_token: String,
    pub completion_anchor: bool,
    pub skipped_deadline_epoch_ms: Vec<i64>,
    pub skip_next_occurrence: bool,
    pub first_projected_deadline_epoch_ms: Option<i64>,
}

pub(crate) fn repetition_skip_sources(
    repository: &dyn TaskRepositoryTrait,
    schedule: &[ScheduledTaskView],
) -> Result<Vec<RepetitionSkipSource>, ApplicationError> {
    let mut first_deadlines = std::collections::HashMap::<Uuid, i64>::new();
    for segment in schedule {
        if let ScheduleOccurrenceKey::Projected {
            source_task_id,
            deadline,
        } = segment.occurrence
        {
            first_deadlines
                .entry(source_task_id)
                .and_modify(|value| *value = (*value).min(deadline.timestamp_millis()))
                .or_insert(deadline.timestamp_millis());
        }
    }
    let mut sources = Vec::new();
    for project in repository.get_all_projects() {
        collect_sources(project, &first_deadlines, &mut sources)?;
    }
    sources.sort_by(|a, b| {
        (&a.source_name, &a.source_task_id).cmp(&(&b.source_name, &b.source_task_id))
    });
    Ok(sources)
}

fn collect_sources(
    task: &TaskHandle,
    first_deadlines: &std::collections::HashMap<Uuid, i64>,
    sources: &mut Vec<RepetitionSkipSource>,
) -> Result<(), ApplicationError> {
    if task
        .is_repeating_task()
        .map_err(ApplicationError::TaskTree)?
    {
        let id = task.get_id().map_err(ApplicationError::TaskTree)?;
        let first = first_deadlines.get(&id).copied();
        sources.push(RepetitionSkipSource {
            source_task_id: id.to_string(),
            source_name: task.get_name().map_err(ApplicationError::TaskTree)?,
            generation_token: generation_token(task)?,
            completion_anchor: task
                .get_repetition_anchor()
                .map_err(ApplicationError::TaskTree)?
                == RepetitionAnchor::Completion,
            skipped_deadline_epoch_ms: task
                .skipped_occurrence_deadlines()
                .map_err(ApplicationError::TaskTree)?
                .iter()
                .map(DateTime::timestamp_millis)
                .collect(),
            skip_next_occurrence: task
                .skip_next_occurrence()
                .map_err(ApplicationError::TaskTree)?,
            first_projected_deadline_epoch_ms: first,
        });
    }
    for child in task.get_children().map_err(ApplicationError::TaskTree)? {
        collect_sources(&child, first_deadlines, sources)?;
    }
    Ok(())
}

fn generation_token(task: &TaskHandle) -> Result<String, ApplicationError> {
    task.get_children()
        .map_err(ApplicationError::TaskTree)?
        .last()
        .map(|child| {
            child
                .get_id()
                .map(|id| id.to_string())
                .map_err(ApplicationError::TaskTree)
        })
        .transpose()
        .map(|id| id.unwrap_or_default())
}

pub(crate) fn set_repetition_skip(
    repository: &dyn TaskRepositoryTrait,
    schedule: &[ScheduledTaskView],
    source_task_id: Uuid,
    deadline: Option<DateTime<Local>>,
    expected_first_deadline: Option<DateTime<Local>>,
    expected_generation_token: Option<&str>,
    skipped: bool,
) -> Result<bool, ApplicationError> {
    let invalid = || ApplicationError::InvalidInput {
        field: "repetition_skip",
        reason: "skip target has changed; reload the task list",
    };
    let source = repository
        .get_by_id(source_task_id)
        .map_err(ApplicationError::TaskTree)?
        .ok_or(ApplicationError::TaskNotFound(source_task_id))?;
    if !source
        .is_repeating_task()
        .map_err(ApplicationError::TaskTree)?
    {
        return Err(invalid());
    }
    let completion = source
        .get_repetition_anchor()
        .map_err(ApplicationError::TaskTree)?
        == RepetitionAnchor::Completion;
    if completion != deadline.is_none() {
        return Err(invalid());
    }
    let already_skipped = match deadline {
        Some(value) => source
            .skipped_occurrence_deadlines()
            .map_err(ApplicationError::TaskTree)?
            .contains(&value),
        None => source
            .skip_next_occurrence()
            .map_err(ApplicationError::TaskTree)?,
    };
    if already_skipped == skipped {
        return Ok(false);
    }
    if skipped {
        if completion && expected_generation_token != Some(generation_token(&source)?.as_str()) {
            return Err(invalid());
        }
        let projected = schedule
            .iter()
            .filter_map(|segment| match segment.occurrence {
                ScheduleOccurrenceKey::Projected {
                    source_task_id: id,
                    deadline,
                } if id == source_task_id => Some(deadline),
                _ => None,
            })
            .collect::<Vec<_>>();
        if let Some(deadline) = deadline {
            if !projected.contains(&deadline) {
                return Err(invalid());
            }
        } else if expected_first_deadline.is_none()
            || projected.iter().min().copied() != expected_first_deadline
        {
            return Err(invalid());
        }
    }
    source
        .set_occurrence_skip(deadline, skipped)
        .map_err(ApplicationError::TaskTree)?;
    Ok(true)
}
