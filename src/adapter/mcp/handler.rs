use super::input::{
    decode_input, BreakdownTaskInput, CompleteTaskInput, CreateTaskInput, DeferRoutineTaskInput,
    DeferTaskInput, DeferTaskTarget, GetFocusInput, GetScheduleInput, GetTaskInput, ListTasksInput,
    ToolInputError, UpdateTaskInput,
};
use super::output::{scheduled_task_view_json, task_view_json};
use super::protocol::{error_response, invalid_params_response, tool_result_response};
use super::{internal_error_response, DeferAvailability};
use crate::adapter::gateway::free_time_manager::FreeTimeManager;
use crate::application::interface::TaskRepositoryTrait;
use crate::application::schedule_use_case::get_schedule;
use crate::application::task_use_case::{
    breakdown_task as breakdown_task_use_case, complete_task as complete_task_use_case,
    create_task as create_task_use_case, defer_routine_task_at_first_available,
    defer_task as defer_task_use_case, defer_task_on_date, find_repetition_duration_update_target,
    get_focus, get_task, list_tasks_page, recurring_occurrence_source, rename_task,
    set_actual_work, set_category, set_deadline, set_estimate, validate_task_name,
    ApplicationError, TaskFactory, TaskView,
};
use crate::entity::task::DurationStatistics;
use chrono::{DateTime, Local};
use serde_json::{json, Value};
use uuid::Uuid;

pub(super) fn call_tool<R: TaskRepositoryTrait>(
    repository: &mut R,
    id: Value,
    request: &Value,
    operation_now: DateTime<Local>,
    factory: &mut TaskFactory<'_>,
    availability: &DeferAvailability,
) -> Value {
    let params = &request["params"];
    match params["name"].as_str() {
        Some("get_focus") => {
            let empty_arguments = json!({});
            let input = match decode_input::<GetFocusInput>(
                params.get("arguments").unwrap_or(&empty_arguments),
            ) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_get_focus(repository, id, input)
        }
        Some("get_task") => {
            let input = match decode_input::<GetTaskInput>(&params["arguments"]) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_get_task(repository, id, input)
        }
        Some("list_tasks") => {
            let empty_arguments = json!({});
            let input = match decode_input::<ListTasksInput>(
                params.get("arguments").unwrap_or(&empty_arguments),
            ) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_list_tasks(repository, id, input)
        }
        Some("get_schedule") => {
            let empty_arguments = json!({});
            let input = match decode_input::<GetScheduleInput>(
                params.get("arguments").unwrap_or(&empty_arguments),
            ) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_get_schedule(repository, id, input)
        }
        Some("fill_leeway") => {
            let input = match decode_input::<super::input::FillLeewayInput>(&params["arguments"]) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_fill_leeway(repository, id, input, availability)
        }
        Some("create_task") => {
            let input = match decode_input::<CreateTaskInput>(&params["arguments"]) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_create_task(repository, id, input, factory)
        }
        Some("breakdown_task") => {
            let input = match decode_input::<BreakdownTaskInput>(&params["arguments"]) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_breakdown_task(repository, id, input, factory)
        }
        Some("defer_task") => {
            let input = match decode_input::<DeferTaskInput>(&params["arguments"]) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_defer_task(repository, id, input, availability)
        }
        Some("defer_routine_task") => {
            let input = match decode_input::<DeferRoutineTaskInput>(&params["arguments"]) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_defer_routine_task(repository, id, input, availability)
        }
        Some("complete_task") => {
            let input = match decode_input::<CompleteTaskInput>(&params["arguments"]) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_complete_task(repository, id, input, operation_now, factory, availability)
        }
        Some("update_task") => {
            let input = match decode_input::<UpdateTaskInput>(&params["arguments"]) {
                Ok(input) => input,
                Err(error) => return tool_input_error_response(id, error),
            };
            call_update_task(repository, id, input)
        }
        _ => error_response(id, -32602, "Unknown tool"),
    }
}

fn call_get_focus<R: TaskRepositoryTrait>(
    repository: &mut R,
    id: Value,
    _input: GetFocusInput,
) -> Value {
    match get_focus(repository) {
        Ok(task) => {
            let task = task.as_ref().map(task_view_json).unwrap_or(Value::Null);
            tool_result_response(id, json!({"task": task}), false)
        }
        Err(error) => internal_error_response(id, &error.to_string()),
    }
}

fn call_get_task<R: TaskRepositoryTrait>(repository: &R, id: Value, input: GetTaskInput) -> Value {
    let task_id = input.task_id.0;

    match get_task(repository, task_id) {
        Ok(Some(task)) => tool_result_response(id, json!({"task": task_view_json(&task)}), false),
        Ok(None) => task_not_found_response(id, task_id, None),
        Err(error) => internal_error_response(id, &error.to_string()),
    }
}

fn call_list_tasks<R: TaskRepositoryTrait>(
    repository: &R,
    id: Value,
    input: ListTasksInput,
) -> Value {
    let request = match input.into_page_request() {
        Ok(request) => request,
        Err(ApplicationError::InvalidInput { field, reason }) => {
            return invalid_input_response(id, field, reason)
        }
        Err(error) => return internal_error_response(id, &error.to_string()),
    };

    match list_tasks_page(repository, request) {
        Ok(page) => tool_result_response(
            id,
            json!({
                "tasks": page.tasks.iter().map(task_view_json).collect::<Vec<_>>(),
                "next_cursor": page.next_cursor,
            }),
            false,
        ),
        Err(ApplicationError::TaskNotFound(task_id)) => {
            task_not_found_response(id, task_id, Some("root_task_id"))
        }
        Err(ApplicationError::InvalidInput { field, reason }) => {
            invalid_input_response(id, field, reason)
        }
        Err(error) => internal_error_response(id, &error.to_string()),
    }
}

pub(super) fn call_get_schedule<R: TaskRepositoryTrait>(
    repository: &R,
    id: Value,
    input: GetScheduleInput,
) -> Value {
    let (from, until) = match input.into_period_with_policy(
        repository.get_last_synced_time(),
        repository.logical_date_time_policy(),
    ) {
        Ok(period) => period,
        Err(ToolInputError::Schema(error)) => return invalid_params_response(id, error),
        Err(ToolInputError::Semantic { field, message }) => {
            return invalid_input_response(id, &field, message)
        }
        Err(ToolInputError::Application(error)) => {
            return internal_error_response(id, &error.to_string())
        }
    };

    match get_schedule(repository) {
        Ok(schedule) => {
            let output = schedule
                .iter()
                .filter(|scheduled| {
                    scheduled.scheduled_start < until && scheduled.scheduled_end > from
                })
                .map(|scheduled| {
                    let actual_task = scheduled
                        .actual_task_id()
                        .map(|task_id| {
                            repository
                                .get_by_id(task_id)
                                .map_err(ApplicationError::TaskTree)?
                                .ok_or(ApplicationError::TaskNotFound(task_id))
                                .and_then(|task| {
                                    TaskView::try_from(&task).map_err(ApplicationError::TaskTree)
                                })
                        })
                        .transpose()?;
                    Ok(scheduled_task_view_json(scheduled, actual_task.as_ref()))
                })
                .collect::<Result<Vec<_>, ApplicationError>>();
            match output {
                Ok(schedule) => tool_result_response(id, json!({"schedule": schedule}), false),
                Err(error) => internal_error_response(id, &error.to_string()),
            }
        }
        Err(error) => internal_error_response(id, &error.to_string()),
    }
}

fn call_create_task<R: TaskRepositoryTrait>(
    repository: &mut R,
    id: Value,
    input: CreateTaskInput,
    factory: &mut TaskFactory<'_>,
) -> Value {
    let task_id = match create_task_use_case(repository, input.into_application(), factory) {
        Ok(task_id) => task_id,
        Err(ApplicationError::InvalidInput { field, reason }) => {
            return invalid_input_response(id, field, reason)
        }
        Err(error) => return internal_error_response(id, &error.to_string()),
    };

    tool_result_response(id, json!({"task_id": task_id.to_string()}), false)
}

fn call_breakdown_task<R: TaskRepositoryTrait>(
    repository: &mut R,
    id: Value,
    input: BreakdownTaskInput,
    factory: &mut TaskFactory<'_>,
) -> Value {
    let input = input.into_application();
    let task_ids = match breakdown_task_use_case(repository, input, factory) {
        Ok(task_ids) => task_ids,
        Err(ApplicationError::TaskNotFound(task_id)) => {
            return task_not_found_response(id, task_id, Some("parent_id"))
        }
        Err(ApplicationError::InvalidInput { field, reason }) => {
            return invalid_input_response(id, field, reason)
        }
        Err(error) => return internal_error_response(id, &error.to_string()),
    };

    tool_result_response(
        id,
        json!({
            "task_ids": task_ids.iter().map(Uuid::to_string).collect::<Vec<_>>()
        }),
        false,
    )
}

fn call_defer_task<R: TaskRepositoryTrait>(
    repository: &mut R,
    id: Value,
    input: DeferTaskInput,
    availability: &DeferAvailability,
) -> Value {
    let (task_id, target) = input.into_parts();

    let result = match target {
        DeferTaskTarget::DateTime(pending_until) => {
            defer_task_use_case(repository, task_id, pending_until).map(|()| None)
        }
        DeferTaskTarget::Date(date) => {
            let mut free_time_manager = match availability.load() {
                Ok(manager) => manager,
                Err(message) => return defer_configuration_error_response(id, &message),
            };
            defer_task_on_date(
                repository,
                task_id,
                date,
                &mut free_time_manager,
                availability.end_of_day_offset_minutes,
            )
            .map(Some)
        }
    };
    match result {
        Ok(Some(pending_until)) => tool_result_response(
            id,
            json!({"task_id": task_id.to_string(), "pending_until": pending_until.to_rfc3339()}),
            false,
        ),
        Ok(None) => tool_result_response(id, json!({"task_id": task_id.to_string()}), false),
        Err(error) => defer_application_error_response(id, error),
    }
}

fn call_defer_routine_task<R: TaskRepositoryTrait>(
    repository: &mut R,
    id: Value,
    input: DeferRoutineTaskInput,
    availability: &DeferAvailability,
) -> Value {
    let task_id = input.into_task_id();
    let mut free_time_manager = match availability.load() {
        Ok(manager) => manager,
        Err(message) => return defer_configuration_error_response(id, &message),
    };

    match defer_routine_task_at_first_available(repository, task_id, &mut free_time_manager) {
        Ok(()) => tool_result_response(id, json!({"task_id": task_id.to_string()}), false),
        Err(error) => defer_application_error_response(id, error),
    }
}

fn defer_application_error_response(id: Value, error: ApplicationError) -> Value {
    match error {
        ApplicationError::TaskNotFound(task_id) => {
            task_not_found_response(id, task_id, Some("task_id"))
        }
        ApplicationError::InvalidInput { field, reason } => {
            invalid_input_response(id, field, reason)
        }
        error => internal_error_response(id, &error.to_string()),
    }
}

fn defer_configuration_error_response(id: Value, message: &str) -> Value {
    super::configuration_error_response(id, "busy_time_slots_yaml_path", message)
}

fn call_complete_task<R: TaskRepositoryTrait>(
    repository: &mut R,
    id: Value,
    input: CompleteTaskInput,
    operation_now: DateTime<Local>,
    factory: &mut TaskFactory<'_>,
    availability: &DeferAvailability,
) -> Value {
    let input = input.into_application(operation_now);
    let task_id = input.task_id;
    let requires_availability = repository
        .get_by_id(task_id)
        .map_err(ApplicationError::TaskTree)
        .and_then(|task| match task {
            Some(task) => recurring_occurrence_source(&task).map(|source| source.is_some()),
            None => Ok(false),
        });
    let mut free_time_manager = match requires_availability {
        Ok(true) => match availability.load() {
            Ok(manager) => manager,
            Err(message) => return defer_configuration_error_response(id, &message),
        },
        Ok(false) => FreeTimeManager::new(),
        Err(error) => return internal_error_response(id, &error.to_string()),
    };
    let output = match complete_task_use_case(
        repository,
        input,
        factory,
        &mut free_time_manager,
        availability.end_of_day_offset_minutes,
    ) {
        Ok(output) => output,
        Err(ApplicationError::TaskNotFound(task_id)) => {
            return task_not_found_response(id, task_id, Some("task_id"))
        }
        Err(ApplicationError::HasUndoneChildren(task_id)) => {
            return has_undone_children_response(id, task_id)
        }
        Err(ApplicationError::InvalidInput { field, reason }) => {
            return invalid_input_response(id, field, reason)
        }
        Err(ApplicationError::TaskTree(error)) => {
            return internal_error_response(id, &error.to_string())
        }
        Err(error) => return internal_error_response(id, &error.to_string()),
    };

    tool_result_response(
        id,
        json!({
            "task_id": task_id.to_string(),
            "next_focus_task_id": output.next_focus_task_id.map(|task_id| task_id.to_string()),
            "next_repetition_task_id": output.next_repetition_task_id.map(|task_id| task_id.to_string())
        }),
        false,
    )
}

fn call_update_task<R: TaskRepositoryTrait>(
    repository: &mut R,
    id: Value,
    input: UpdateTaskInput,
) -> Value {
    let input = input.into_changes();

    if let Some(name) = input.name.as_deref() {
        if let Err(error) = validate_task_name(name, "name") {
            return update_task_application_error_response(id, error);
        }
    }

    let statistics = if let Some(statistics) = input.duration_statistics {
        match DurationStatistics::new(
            statistics.sample_size,
            statistics.mean_duration_seconds,
            statistics.m2_duration_seconds_squared,
        ) {
            Ok(statistics) => Some(statistics),
            Err(reason) => return invalid_input_response(id, "duration_statistics", reason),
        }
    } else {
        None
    };

    let repetition_update_field = if statistics.is_some() {
        Some("duration_statistics")
    } else if input.repetition_duration_updates_enabled.is_some() {
        Some("repetition_duration_updates_enabled")
    } else {
        None
    };
    let repetition_target = if let Some(field) = repetition_update_field {
        match find_repetition_duration_update_target(repository, input.task_id, field) {
            Ok(task) => Some(task),
            Err(error) => return update_task_application_error_response(id, error),
        }
    } else {
        None
    };

    if let Some(estimated_work_seconds) = input.estimated_work_seconds {
        if let Err(error) = set_estimate(repository, input.task_id, estimated_work_seconds) {
            return update_task_application_error_response(id, error);
        }
    }
    if let Some(actual_work_seconds) = input.actual_work_seconds {
        if let Err(error) = set_actual_work(repository, input.task_id, actual_work_seconds) {
            return update_task_application_error_response(id, error);
        }
    }
    if let Some(deadline_time) = input.deadline_time {
        if let Err(error) = set_deadline(repository, input.task_id, deadline_time) {
            return update_task_application_error_response(id, error);
        }
    }
    if let Some(category) = input.category {
        if let Err(error) = set_category(repository, input.task_id, category) {
            return update_task_application_error_response(id, error);
        }
    }

    if let Some(target) = repetition_target {
        if let Some(statistics) = statistics {
            if let Err(error) = target.set_duration_statistics(statistics) {
                return update_task_application_error_response(
                    id,
                    ApplicationError::TaskTree(error),
                );
            }
        }
        if let Some(enabled) = input.repetition_duration_updates_enabled {
            if let Err(error) = target.set_repetition_duration_updates_enabled(enabled) {
                return update_task_application_error_response(
                    id,
                    ApplicationError::TaskTree(error),
                );
            }
        }
    }

    if let Some(name) = input.name.as_deref() {
        if let Err(error) = rename_task(repository, input.task_id, name) {
            return update_task_application_error_response(id, error);
        }
    }

    tool_result_response(id, json!({"task_id": input.task_id.to_string()}), false)
}

pub(super) fn tool_call_succeeded_with_mutation(request: &Value, response: &Value) -> bool {
    if request["params"]["name"] == "fill_leeway" {
        return response["result"]["structuredContent"]["applied"] == true;
    }
    matches!(
        request["params"]["name"].as_str(),
        Some(
            "create_task"
                | "breakdown_task"
                | "defer_task"
                | "defer_routine_task"
                | "complete_task"
                | "update_task"
        )
    ) && response.get("error").is_none()
        && response["result"]["isError"] != Value::Bool(true)
}

fn invalid_input_response(id: Value, field: &str, message: &str) -> Value {
    tool_result_response(
        id,
        json!({
            "error": {
                "code": "invalid_input",
                "message": message,
                "field": field
            }
        }),
        true,
    )
}

fn tool_input_error_response(id: Value, error: ToolInputError) -> Value {
    match error {
        ToolInputError::Schema(error) => invalid_params_response(id, error),
        ToolInputError::Semantic { field, message } => invalid_input_response(id, &field, message),
        ToolInputError::Application(error) => internal_error_response(id, &error.to_string()),
    }
}

fn task_not_found_response(id: Value, task_id: Uuid, field: Option<&str>) -> Value {
    let mut error = json!({
        "code": "task_not_found",
        "message": format!("task not found: {task_id}"),
        "task_id": task_id.to_string()
    });
    if let Some(field) = field {
        error["field"] = Value::String(field.to_string());
    }
    tool_result_response(id, json!({"error": error}), true)
}

fn has_undone_children_response(id: Value, task_id: Uuid) -> Value {
    tool_result_response(
        id,
        json!({
            "error": {
                "code": "has_undone_children",
                "message": format!("task has undone children: {task_id}"),
                "task_id": task_id.to_string(),
                "field": "task_id"
            }
        }),
        true,
    )
}

fn update_task_application_error_response(id: Value, error: ApplicationError) -> Value {
    match error {
        ApplicationError::TaskNotFound(task_id) => {
            task_not_found_response(id, task_id, Some("task_id"))
        }
        ApplicationError::InvalidInput { field, reason } => {
            invalid_input_response(id, field, reason)
        }
        error => internal_error_response(id, &error.to_string()),
    }
}

fn call_fill_leeway<R: TaskRepositoryTrait>(
    repo: &R,
    id: Value,
    input: super::input::FillLeewayInput,
    availability: &DeferAvailability,
) -> Value {
    use super::input::OptionalValue;
    use crate::application::pack_use_case::fill_leeway;
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut free = match availability.load() {
        Ok(f) => f,
        Err(e) => return defer_configuration_error_response(id, &e),
    };
    let weekly_free_minutes = free.weekly_free_minute_flags();
    let date = input.dist_date.0;
    let plan = match fill_leeway::plan(
        repo,
        &mut free,
        date,
        availability.end_of_day_offset_minutes,
    ) {
        Ok(p) => p,
        Err(ApplicationError::InvalidInput { field, reason }) => {
            return invalid_input_response(id, field, reason)
        }
        Err(e) => return internal_error_response(id, &e.to_string()),
    };
    let moves = plan
        .moves
        .iter()
        .map(|m| {
            let mut movement = json!({
                "task_id": m.task_id,
                "name": m.name,
                "src_date": m.source_date,
                "dist_date": m.target_date,
                "work_seconds": m.work_seconds
            });
            if let Some(parent) = plan.parent_deferrals.get(&m.task_id) {
                movement["parent_deferral"] = json!({
                    "task_id": parent.task_id,
                    "name": parent.name,
                    "pending_until": parent.pending_until,
                });
            }
            movement
        })
        .collect::<Vec<_>>();
    let mut hash = DefaultHasher::new();
    (
        date,
        &moves,
        availability.end_of_day_offset_minutes,
        availability.policy.start_of_day_time(),
        weekly_free_minutes,
    )
        .hash(&mut hash);
    let plan_id = format!("{:016x}", hash.finish());
    let applied = if let OptionalValue::Value(approved) = input.approved_plan {
        if approved != plan_id || moves.is_empty() {
            return invalid_input_response(
                id,
                "approved_plan",
                "plan changed or empty; preview again and obtain approval",
            );
        }
        if let Err(e) = fill_leeway::apply(repo, &plan) {
            return internal_error_response(id, &e.to_string());
        }
        true
    } else {
        false
    };
    tool_result_response(
        id,
        json!({"applied":applied,"plan_id":plan_id,"moves":moves,"before_seconds":plan.before,"after_seconds":plan.after}),
        false,
    )
}

#[cfg(test)]
#[path = "handler_tests.rs"]
mod typed_handler_contract_tests;
