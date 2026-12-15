use super::input::{
    generated_input_schema, BreakdownTaskInput, CompleteTaskInput, CreateTaskInput,
    DeferRoutineTaskInput, DeferTaskInput, GetFocusInput, GetScheduleInput, GetTaskInput,
    ListTasksInput, UpdateTaskInput,
};
use serde_json::{json, Value};

pub(super) fn tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "get_focus",
            "description": "Return the task Schronu currently recommends working on in the task field; task is null when no task is available.",
            "inputSchema": generated_input_schema::<GetFocusInput>()
        }),
        json!({
            "name": "get_task",
            "description": "Return an existing task by its UUID.",
            "inputSchema": generated_input_schema::<GetTaskInput>()
        }),
        json!({
            "name": "list_tasks",
            "description": "List tasks in project-tree pre-order, optionally filtered by period, effective status, category, name query, and root subtree. Returns at most 100 tasks by default with an opaque next_cursor; limit accepts 1 through 500, and unbounded returns all matches. Different filters are combined using AND.",
            "inputSchema": generated_input_schema::<ListTasksInput>()
        }),
        json!({
            "name": "get_schedule",
            "description": "Return calculated schedule segments whose intervals overlap the selected range of local logical days. Logical days start at 06:00 local time. Stored occurrences include actionable task_id. Read-only projected recurrence occurrences instead include occurrence_key and source_task_id, without task_id.",
            "inputSchema": generated_input_schema::<GetScheduleInput>()
        }),
        json!({
            "name": "fill_leeway",
            "description": "Preview pulling only non-recurring tasks forward from the nearest eligible later days within the 28-day calendar, from today through dist_date inclusive. A move may include parent_deferral to hold its direct parent until the original day. Only after user approval, repeat with the returned plan_id in approved_plan to save the same moves.",
            "inputSchema": generated_input_schema::<super::input::FillLeewayInput>()
        }),
        json!({
            "name": "create_task",
            "description": "Create a new root project task. Its original status is Todo when pending_until is omitted and Pending when provided; if that time is not in the future, its effective status can be Todo.",
            "inputSchema": generated_input_schema::<CreateTaskInput>()
        }),
        json!({
            "name": "breakdown_task",
            "description": "Create a chain of one to 64 tasks beneath an existing task, in the supplied name order. Returns task_ids in that order. Every created task inherits the original parent's deadline when present. Original status is Todo without pending_until and Pending with it; deadline policy can move pending_until earlier.",
            "inputSchema": generated_input_schema::<BreakdownTaskInput>()
        }),
        json!({
            "name": "defer_task",
            "description": "Defer an existing task using exactly one of pending_until or pending_until_date. An explicit time uses the existing deadline policy. A date searches for the first time outside weekly busy slots at or after the server-local logical day's start, within seven logical days and the deadline limit. For a date, returns the stored pending_until alongside task_id; if no time qualifies, leaves the task unchanged.",
            "inputSchema": generated_input_schema::<DeferTaskInput>()
        }),
        json!({
            "name": "defer_routine_task",
            "description": "Move an existing routine task to its next repetition cycle. If the shifted start is free, save pending_until at the first free time from 06:00 on its logical day. If the shifted start falls within a weekly busy slot, save the first free time after the shifted start. If no free time is available from the shifted start through the deadline limit, leave the task unchanged. The task must have a deadline and a parent whose repetition interval is set.",
            "inputSchema": generated_input_schema::<DeferRoutineTaskInput>()
        }),
        json!({
            "name": "complete_task",
            "description": "Complete an existing task that has no unfinished children. This records an end time and can add work seconds; completing a child of a routine parent can create the next occurrence and adjust the parent's estimate. This operation is not idempotent: calling it again for an already completed task adds the requested work again and can create another routine occurrence.",
            "inputSchema": generated_input_schema::<CompleteTaskInput>()
        }),
        json!({
            "name": "update_task",
            "description": "Update an existing task's name, estimate, actual work seconds, deadline, project category, recurring duration statistics, or automatic recurring duration updates. Include at least one update field. Updates are applied in estimate, actual work, deadline, category, duration statistics, automatic duration updates, then name order.",
            "inputSchema": generated_input_schema::<UpdateTaskInput>()
        }),
    ]
}
