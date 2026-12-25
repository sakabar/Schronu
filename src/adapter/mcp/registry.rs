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
            "description": "Return the task Schronu currently recommends working on in the task field; task is null when no task is available.\n\nArguments: none; pass {}.",
            "inputSchema": generated_input_schema::<GetFocusInput>()
        }),
        json!({
            "name": "get_task",
            "description": "Return an existing task by its UUID.\n\nArguments: required `task_id` (UUID string).",
            "inputSchema": generated_input_schema::<GetTaskInput>()
        }),
        json!({
            "name": "list_tasks",
            "description": "List tasks in project-tree pre-order, optionally filtered by period, effective status, category, name query, and root subtree. Returns at most 100 tasks by default with an opaque next_cursor; limit accepts 1 through 500, and unbounded returns all matches. Different filters are combined using AND.\n\nArguments: all optional: `period` (object with required `field`: scheduled_start, created_at, deadline, or completed_at; `from` and `until`: RFC 3339 strings with Z or numeric UTC offset; from inclusive, until exclusive), `statuses` (array of todo, pending, done), `categories` (array of earning, sustaining, recovery, investment, consumption, or null for uncategorized), `query` (task-name substring string), `root_task_id` (UUID string), `limit` (integer 1..500, default 100), `cursor` (opaque next_cursor string from the previous page), `unbounded` (boolean, default false). Omitted period and omitted or empty filter arrays do not filter. Use the same filters with cursor; omit limit and cursor when unbounded is true. Null is allowed only as an element of categories.",
            "inputSchema": generated_input_schema::<ListTasksInput>()
        }),
        json!({
            "name": "get_schedule",
            "description": "Return calculated schedule segments whose intervals overlap the selected range of local logical days. Logical days start at the configured start_of_day_time in server-local time (06:00 by default). Stored occurrences include actionable task_id. Read-only projected recurrence occurrences instead include occurrence_key and source_task_id, without task_id.\n\nArguments: optional `from` and `until` (YYYY-MM-DD strings, server-local logical dates). Both: from the configured boundary on from inclusive to the boundary on until exclusive; from only: that logical day; until only: now to the boundary on until; neither: now to the next configured boundary. Null is not accepted.",
            "inputSchema": generated_input_schema::<GetScheduleInput>()
        }),
        json!({
            "name": "fill_leeway",
            "description": "Preview pulling only non-recurring tasks forward from the nearest eligible later days within the 28-day calendar, from today through dist_date inclusive. A move may include parent_deferral to hold its direct parent until the original day. Only after user approval, repeat with the returned plan_id in approved_plan to save the same moves.\n\nArguments: required `dist_date` (YYYY-MM-DD string, from today through today + 27 days); optional `approved_plan` (string, the plan_id returned by a preview). Omit approved_plan to preview; supply it only after user approval. Null is not accepted.",
            "inputSchema": generated_input_schema::<super::input::FillLeewayInput>()
        }),
        json!({
            "name": "create_task",
            "description": "Create a new root project task. Its original status is Todo when pending_until is omitted and Pending when provided; if that time is not in the future, its effective status can be Todo.\n\nArguments: required `name` (string, non-empty after trimming, not an ASCII integer with an optional sign); optional `estimated_work_seconds` (non-negative integer seconds, default 900), `pending_until` (RFC 3339 string with Z or numeric UTC offset). Null is not accepted. To set a deadline, use update_task with the returned task_id and deadline_time after creation; create_task has no deadline argument.",
            "inputSchema": generated_input_schema::<CreateTaskInput>()
        }),
        json!({
            "name": "breakdown_task",
            "description": "Create a chain of one to 64 tasks beneath an existing task, in the supplied name order. Returns task_ids in that order. Every created task inherits the original parent's deadline when present. Original status is Todo without pending_until and Pending with it; deadline policy can move pending_until earlier.\n\nArguments: required `parent_id` (UUID string), `names` (array of 1..64 strings, each non-empty after trimming and not an ASCII integer with an optional sign); optional `pending_until` (RFC 3339 string with Z or numeric UTC offset, applied to every new task). Null is not accepted. Omit pending_until for original status Todo.",
            "inputSchema": generated_input_schema::<BreakdownTaskInput>()
        }),
        json!({
            "name": "defer_task",
            "description": "Defer an existing task using exactly one of pending_until or pending_until_date. An explicit time uses the existing deadline policy. A date searches for the first time outside weekly busy slots at or after the server-local logical day's start, within seven logical days and the deadline limit. For a date, returns the stored pending_until alongside task_id; if no time qualifies, leaves the task unchanged.\n\nArguments: required `task_id` (UUID string) and exactly one of `pending_until` (RFC 3339 string with Z or numeric UTC offset) or `pending_until_date` (YYYY-MM-DD string, server-local logical date, today or later). Null is not accepted.",
            "inputSchema": generated_input_schema::<DeferTaskInput>()
        }),
        json!({
            "name": "defer_routine_task",
            "description": "Move an existing routine task to its next repetition cycle. If the shifted start is free, save pending_until at the first free time from the configured day-start boundary on its logical day. If the shifted start falls within a weekly busy slot, save the first free time after the shifted start. If no free time is available from the shifted start through the deadline limit, leave the task unchanged. The task must have a deadline and a parent whose repetition interval is set.\n\nArguments: required `task_id` (UUID string). No other arguments are accepted.",
            "inputSchema": generated_input_schema::<DeferRoutineTaskInput>()
        }),
        json!({
            "name": "complete_task",
            "description": "Complete an existing task that has no unfinished children. This records an end time and can add work seconds; completing a child of a routine parent can create the next occurrence and adjust the parent's estimate. This operation is not idempotent: calling it again for an already completed task adds the requested work again and can create another routine occurrence.\n\nArguments: required `task_id` (UUID string); optional `finished_at` (RFC 3339 string with Z or numeric UTC offset, default operation time), `additional_actual_work_seconds` (non-negative integer seconds to add, default 0). Null is not accepted.",
            "inputSchema": generated_input_schema::<CompleteTaskInput>()
        }),
        json!({
            "name": "update_task",
            "description": "Update an existing task's name, estimate, actual work seconds, deadline, project category, recurring duration statistics, or automatic recurring duration updates. Include at least one update field. Updates are applied in estimate, actual work, deadline, category, duration statistics, automatic duration updates, then name order.\n\nArguments: required `task_id` (UUID string) and at least one of these update fields: `name` (string, not blank, not an ASCII integer with an optional sign, no Unicode control characters; stored verbatim), `estimated_work_seconds` (non-negative integer seconds), `actual_work_seconds` (non-negative integer seconds, absolute replacement; 0 resets), `deadline_time` (RFC 3339 string with Z or numeric UTC offset, or null to clear the target only), `category` (earning, sustaining, recovery, investment, consumption, or null to clear; applies to the root project), `duration_statistics` (object with all three required: `sample_size` as a non-negative integer, `mean_duration_seconds` and `m2_duration_seconds_squared` as numbers; applies to a recurring parent), `repetition_duration_updates_enabled` (boolean). Omitted fields are unchanged. Only deadline_time and category accept null. A non-null deadline_time caps unfinished target and descendant deadlines without extending earlier deadlines; a completed target is unchanged. Use deadline_time, never deadline or deadline_date. Example arguments: {\"task_id\":\"80d7db87-324e-4e8d-a5b7-ff78cd5bf39a\",\"deadline_time\":\"2026-12-25T19:00:00+09:00\"}. To clear: {\"task_id\":\"80d7db87-324e-4e8d-a5b7-ff78cd5bf39a\",\"deadline_time\":null}.",
            "inputSchema": generated_input_schema::<UpdateTaskInput>()
        }),
    ]
}
