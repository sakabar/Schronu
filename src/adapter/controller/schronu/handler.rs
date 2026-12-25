use super::command::{
    validate_command_input, Command, CommandAction, CommandKind, CommandParseError,
    CommandValidationError, DeferDate, InteractiveShortcut, PackDate,
};
use super::renderer::{
    CompletedTaskReportDisplay, DisplayModel, FlattenDisplay, FlattenReason, FlattenReasonSummary,
    FlattenRow, FlattenUnresolvedDay, MessageLevel, PackDisplay, PackRow, TreeDisplay,
};
use crate::application::daily_capacity::try_local_date_and_time;
use crate::application::daily_capacity::LogicalDateTimePolicyExt;
use crate::application::flatten_use_case::{FlattenResult, UnresolvedReason};
use crate::application::pack_use_case::fill_leeway::{Plan, DAYS};
use crate::application::task_use_case::{
    estimated_work_seconds_from_minutes, validate_task_name, ApplicationError, BreakdownTaskInput,
    CompleteTaskInput, CreateRepetitionInput, CreateTaskInput, TaskCreationDay,
};
use crate::entity::task::{Status, TaskAttr, TaskHandle, TaskTreeError};
use chrono::{DateTime, Datelike, Days, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use regex::Regex;
use std::cmp::min;
use uuid::Uuid;

const HOBBY_PROJECT_INITIAL_DEFER_DAYS: i64 = 1400;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ExternalRequest {
    OpenFocusedLink,
    TimerShortcut,
    ForgetTimerRecord,
    OpenObsidianRootSearch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FocusSelection {
    HighestPriority,
    LowestPriority { recent_days: i64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FocusChange {
    Keep,
    Clear,
    Set(Uuid),
    SelectionMode(FocusSelection),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FocusSessionEffect {
    Keep,
    TuckAway,
    RestoreSelectionIfFocusChanged,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct CommandOutcome {
    pub(super) kind: CommandKind,
    pub(super) display: DisplayModel,
    pub(super) external_request: Option<ExternalRequest>,
    pub(super) focus_change: FocusChange,
    pub(super) focus_session_effect: FocusSessionEffect,
}

pub(super) trait CommandContext:
    ProjectCommandContext
    + TaskTreeCommandContext
    + TaskAttributeCommandContext
    + DeferCommandContext
    + FinishPlacementCommandContext
{
}

impl<T> CommandContext for T where
    T: ProjectCommandContext
        + TaskTreeCommandContext
        + TaskAttributeCommandContext
        + DeferCommandContext
        + FinishPlacementCommandContext
        + ?Sized
{
}

pub(super) trait ProjectCommandContext {
    fn logical_date_time_policy(&self) -> crate::entity::datetime::LogicalDateTimePolicy {
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        )
    }
    fn last_synced_time(&self) -> DateTime<Local>;
    fn focused_task(&mut self) -> Result<Option<TaskHandle>, ApplicationError>;
    fn create_task(&mut self, input: CreateTaskInput) -> Result<Uuid, ApplicationError>;
    fn breakdown_task(&mut self, input: BreakdownTaskInput) -> Result<Vec<Uuid>, ApplicationError>;
    fn create_task_attr(&mut self, name: &str) -> TaskAttr;
    fn create_repetition(
        &mut self,
        input: CreateRepetitionInput,
    ) -> Result<Vec<Uuid>, ApplicationError>;
    fn focused_task_id(&self) -> Option<Uuid>;
    fn set_focused_task_id(&mut self, task_id_opt: Option<Uuid>);
    fn completed_task_report(
        &mut self,
        logical_date: NaiveDate,
    ) -> Result<CompletedTaskReportDisplay, ApplicationError>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TaskListOrder {
    ScheduledStartDesc,
    LowPriorityTail,
}

#[derive(Debug)]
pub(super) enum NextUpResult {
    NoDisplay,
    ReportedError(ApplicationError),
}

pub(super) trait TaskTreeCommandContext {
    fn show_tree(&mut self) -> Result<TreeDisplay, ApplicationError>;
    fn show_ancestor(&mut self) -> Result<TreeDisplay, ApplicationError>;
    fn focus_root(&mut self) -> Result<(), ApplicationError>;
    fn show_leaves(&mut self) -> Result<TreeDisplay, ApplicationError>;
    fn show_task_list(
        &mut self,
        pattern: Option<&str>,
        order: TaskListOrder,
        resolve_pattern: bool,
    ) -> Result<DisplayModel, ApplicationError>;
    fn focus(&mut self, task_id: Uuid);
    fn pick(&mut self, task_id: Option<Uuid>) -> Result<(), ApplicationError>;
    fn focus_parent(&mut self) -> Result<(), ApplicationError>;
    fn focus_children(&mut self) -> Result<Option<DisplayModel>, ApplicationError>;
    fn focus_deepest(&mut self) -> Result<Option<DisplayModel>, ApplicationError>;
    fn next_up(
        &mut self,
        name: &str,
        estimated_minutes: Option<i64>,
    ) -> Result<NextUpResult, ApplicationError>;
}

pub(super) trait TaskAttributeCommandContext {
    fn rename(&mut self, name: &str) -> Result<(), ApplicationError>;
    fn set_deadline(&mut self, values: &[String]) -> Result<(), HandlerError>;
    fn set_estimate(&mut self, minutes: i64) -> Result<(), ApplicationError>;
    fn arrange(
        &mut self,
        minutes: Option<i64>,
        includes_zero_estimate: bool,
    ) -> Result<(), ApplicationError>;
    fn set_actual(&mut self, minutes: i64) -> Result<(), ApplicationError>;
    fn set_priority(&mut self, priority: i64) -> Result<(), ApplicationError>;
    fn set_category(&mut self, value: &str) -> Result<(), HandlerError>;
    fn add_work(&mut self, minutes: Option<i64>) -> Result<(), ApplicationError>;
    fn complete_work_slice(&mut self, minutes: Option<i64>) -> Result<(), ApplicationError>;
}

pub(super) trait DeferCommandContext {
    fn defer(&mut self, amount: i64, unit: &str) -> Result<(), DeferCommandError>;
    fn defer_on_date(&mut self, date: &DeferDate) -> Result<(), DeferCommandError>;
    fn defer_expression(&mut self, values: &[String]) -> Result<(), DeferCommandError>;
    fn defer_next_morning(&mut self) -> Result<(), DeferCommandError>;
    fn defer_next_week(&mut self) -> Result<(), DeferCommandError>;
    fn defer_routine(&mut self) -> Result<(), ApplicationError>;
    fn defer_five_years(&mut self) -> Result<(), DeferCommandError>;
    fn defer_all_frequent_routines(&mut self) -> Result<(), ApplicationError>;
    fn prepare_escape(&mut self) -> Result<bool, ApplicationError>;
    fn extrude(&mut self, step_days: Option<u16>) -> Result<(), ApplicationError>;
    fn clear_or_gather(
        &mut self,
        kind: CommandKind,
        values: &[String],
    ) -> Result<(), ApplicationError>;
}

pub(super) trait FinishPlacementCommandContext {
    fn placement_policy(&self) -> crate::entity::datetime::LogicalDateTimePolicy {
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        )
    }
    fn last_synced_time(&self) -> DateTime<Local>;
    fn focus_started_datetime(&self) -> DateTime<Local>;
    fn focused_task(&self) -> Result<Option<TaskHandle>, ApplicationError>;
    fn show_focused_tree(&mut self) -> Result<TreeDisplay, ApplicationError>;
    fn complete_focused_task(
        &mut self,
        input: CompleteTaskInput,
        exclude_from_duration_statistics: bool,
    ) -> Result<Option<Uuid>, ApplicationError>;
    fn set_focused_task_id(&mut self, task_id_opt: Option<Uuid>);
    fn pack(&mut self, last: NaiveDate, preview: bool) -> Result<Plan, ApplicationError>;
    fn flatten(&mut self) -> Result<FlattenResult, ApplicationError>;
}

#[derive(Debug)]
pub(super) enum DeferCommandError {
    Parse(CommandParseError),
    Application(ApplicationError),
}

#[derive(Debug)]
pub(super) enum HandlerError {
    Parse(CommandParseError),
    Application(ApplicationError),
}

impl std::fmt::Display for HandlerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(error) => error.fmt(formatter),
            Self::Application(error) => write!(formatter, "操作エラー: {error}"),
        }
    }
}

impl std::error::Error for HandlerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Parse(error) => Some(error),
            Self::Application(error) => Some(error),
        }
    }
}

impl From<ApplicationError> for HandlerError {
    fn from(error: ApplicationError) -> Self {
        Self::Application(error)
    }
}

impl From<CommandValidationError> for HandlerError {
    fn from(error: CommandValidationError) -> Self {
        match error {
            CommandValidationError::Parse(error) => Self::Parse(error),
            CommandValidationError::Application(error) => Self::Application(error),
        }
    }
}

impl From<DeferCommandError> for HandlerError {
    fn from(error: DeferCommandError) -> Self {
        match error {
            DeferCommandError::Parse(error) => Self::Parse(error),
            DeferCommandError::Application(error) => Self::Application(error),
        }
    }
}

impl std::fmt::Display for DeferCommandError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(error) => error.fmt(formatter),
            Self::Application(error) => write!(formatter, "操作エラー: {error}"),
        }
    }
}

impl From<ApplicationError> for DeferCommandError {
    fn from(error: ApplicationError) -> Self {
        Self::Application(error)
    }
}

impl CommandOutcome {
    fn empty(kind: CommandKind) -> Self {
        Self {
            kind,
            display: DisplayModel::default(),
            external_request: None,
            focus_change: FocusChange::Keep,
            focus_session_effect: FocusSessionEffect::Keep,
        }
    }

    fn semantic_empty(kind: CommandKind) -> Self {
        let mut outcome = Self::empty(kind);
        outcome.display = DisplayModel::empty();
        outcome
    }
}

pub(super) fn handle(command: &Command) -> Option<CommandOutcome> {
    let kind = command.kind();
    let mut outcome = CommandOutcome::empty(kind);

    match command {
        Command::Noop => {}
        Command::TuckAway => outcome.focus_session_effect = FocusSessionEffect::TuckAway,
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Open,
            ..
        }) => outcome.external_request = Some(ExternalRequest::OpenFocusedLink),
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Timer,
            ..
        }) => outcome.external_request = Some(ExternalRequest::TimerShortcut),
        Command::Action(CommandAction::TimerForget) => {
            outcome.external_request = Some(ExternalRequest::ForgetTimerRecord);
        }
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Obsidian,
            ..
        }) => outcome.external_request = Some(ExternalRequest::OpenObsidianRootSearch),
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Unfocus,
            ..
        }) => outcome.focus_change = FocusChange::Clear,
        Command::Action(CommandAction::FocusMode {
            kind: CommandKind::FocusHighest,
            ..
        }) => {
            outcome.focus_change = FocusChange::SelectionMode(FocusSelection::HighestPriority);
            outcome.display = DisplayModel::Message {
                level: MessageLevel::Plain,
                text: "フォーカス選択モード: 高".to_string(),
            };
        }
        Command::Action(CommandAction::FocusMode {
            kind: CommandKind::FocusLowest,
            recent_days,
            ..
        }) => {
            let recent_days = recent_days.unwrap_or(0);
            outcome.focus_change =
                FocusChange::SelectionMode(FocusSelection::LowestPriority { recent_days });
            let label = if recent_days == 0 {
                "低".to_string()
            } else {
                format!("低 {recent_days}")
            };
            outcome.display = DisplayModel::Message {
                level: MessageLevel::Plain,
                text: format!("フォーカス選択モード: {label}"),
            };
        }
        _ => return None,
    }

    Some(outcome)
}

pub(super) fn handle_command<C: CommandContext + ?Sized>(
    command: &Command,
    context: &mut C,
) -> Result<Option<CommandOutcome>, HandlerError> {
    validate_command_input(command)?;
    if command.kind() == CommandKind::Verify {
        return Ok(None);
    }
    if let Command::Focus { task_id } = command {
        let mut outcome = CommandOutcome::empty(CommandKind::Focus);
        outcome.focus_change = FocusChange::Set(*task_id);
        return Ok(Some(outcome));
    }
    if let Some(outcome) = handle(command) {
        return Ok(Some(outcome));
    }
    if let Command::Completed { date } = command {
        let logical_date = super::command_context::resolve_completed_logical_date_with_policy(
            ProjectCommandContext::logical_date_time_policy(context),
            date.as_deref(),
            ProjectCommandContext::last_synced_time(context),
        )?;
        return Ok(Some(CommandOutcome {
            kind: CommandKind::Completed,
            display: DisplayModel::CompletedTaskReport(
                context.completed_task_report(logical_date)?,
            ),
            external_request: None,
            focus_change: FocusChange::Keep,
            focus_session_effect: FocusSessionEffect::Keep,
        }));
    }
    if let Some(outcome) = handle_project_command(command, context)? {
        return Ok(Some(outcome));
    }
    if let Some(outcome) = handle_breakdown_split_command(command, context)? {
        return Ok(Some(outcome));
    }
    if let Some(outcome) = handle_task_attribute_command(command, context)? {
        return Ok(Some(outcome));
    }
    if let Some(outcome) = handle_defer_command(command, context)? {
        return Ok(Some(outcome));
    }
    if let Some(outcome) = handle_finish_placement_command(command, context)? {
        return Ok(Some(outcome));
    }
    if let Some(outcome) = handle_task_tree_command(command, context)? {
        return Ok(Some(outcome));
    }

    Ok(None)
}

pub(super) fn handle_task_tree_command<C: TaskTreeCommandContext + ?Sized>(
    command: &Command,
    context: &mut C,
) -> Result<Option<CommandOutcome>, ApplicationError> {
    let mut semantic_display = None;
    let kind = command.kind();

    match command {
        Command::ShowAll { pattern } => {
            semantic_display = Some(context.show_task_list(
                pattern.as_deref(),
                TaskListOrder::ScheduledStartDesc,
                true,
            )?)
        }
        Command::Focus { task_id } => context.focus(*task_id),
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Tree,
            ..
        }) => semantic_display = Some(DisplayModel::Tree(context.show_tree()?)),
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Ancestor,
            ..
        }) => semantic_display = Some(DisplayModel::Tree(context.show_ancestor()?)),
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Root,
            ..
        }) => context.focus_root()?,
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Leaves,
            ..
        }) => semantic_display = Some(DisplayModel::Tree(context.show_leaves()?)),
        Command::Action(CommandAction::OptionalPattern {
            kind: CommandKind::Tail,
            pattern,
            ..
        }) => {
            semantic_display = Some(context.show_task_list(
                Some(pattern.as_deref().unwrap_or("今")),
                TaskListOrder::LowPriorityTail,
                false,
            )?)
        }
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Today,
            ..
        }) => {
            semantic_display = Some(context.show_task_list(
                Some("今"),
                TaskListOrder::ScheduledStartDesc,
                false,
            )?)
        }
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::NonRepetitive,
            ..
        }) => {
            semantic_display =
                Some(context.show_task_list(Some("単"), TaskListOrder::ScheduledStartDesc, true)?)
        }
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Calendar,
            ..
        }) => {
            semantic_display = Some(context.show_task_list(
                Some("暦"),
                TaskListOrder::ScheduledStartDesc,
                false,
            )?)
        }
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Band,
            ..
        }) => {
            semantic_display = Some(context.show_task_list(
                Some("帯"),
                TaskListOrder::ScheduledStartDesc,
                false,
            )?)
        }
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::RoutineLoad,
            ..
        }) => {
            semantic_display = Some(context.show_task_list(
                Some("荷"),
                TaskListOrder::ScheduledStartDesc,
                false,
            )?)
        }
        Command::Action(CommandAction::Pick { task_id }) => context.pick(*task_id)?,
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Parent,
            ..
        }) => context.focus_parent()?,
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Children,
            ..
        }) => semantic_display = context.focus_children()?,
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Deepest,
            ..
        }) => semantic_display = context.focus_deepest()?,
        Command::Action(CommandAction::TaskWithEstimate {
            kind: CommandKind::NextUp,
            name,
            estimated_minutes,
            ..
        }) => {
            semantic_display = match context.next_up(name, *estimated_minutes)? {
                NextUpResult::NoDisplay => None,
                NextUpResult::ReportedError(error) => Some(DisplayModel::Message {
                    level: MessageLevel::Error,
                    text: HandlerError::Application(error).to_string(),
                }),
            }
        }
        _ => return Ok(None),
    }

    let mut outcome = CommandOutcome::empty(kind);
    if let Some(display) = semantic_display {
        outcome.display = display;
    } else {
        return Ok(Some(CommandOutcome::semantic_empty(kind)));
    }
    Ok(Some(outcome))
}

pub(super) fn handle_project_command<C: ProjectCommandContext + ?Sized>(
    command: &Command,
    context: &mut C,
) -> Result<Option<CommandOutcome>, ApplicationError> {
    let action = match command {
        Command::Action(action) => action,
        _ => return Ok(None),
    };
    let kind = command.kind();

    match action {
        CommandAction::NewProject {
            kind,
            name,
            estimated_minutes,
            ..
        } => {
            if !matches!(
                kind,
                CommandKind::NewProject | CommandKind::HobbyProject | CommandKind::UnplannedProject
            ) {
                return Ok(None);
            }
            execute_start_new_project(context, *kind, name, *estimated_minutes)?;
            Ok(Some(project_command_outcome(*kind, Vec::new(), None)))
        }
        CommandAction::Sequential {
            name,
            estimated_minutes,
            begin_index,
            end_index,
            suffix,
        } => {
            let (Ok(begin_index), Ok(end_index)) =
                (u64::try_from(*begin_index), u64::try_from(*end_index))
            else {
                return Ok(Some(project_command_outcome(kind, Vec::new(), None)));
            };
            if begin_index > end_index {
                return Ok(Some(project_command_outcome(kind, Vec::new(), None)));
            }
            let focused_task_opt = context.focused_task()?;
            let suffix = suffix
                .as_ref()
                .map_or_else(String::new, |suffix| format!("-{suffix}"));
            let result = execute_breakdown_sequentially(
                context,
                &focused_task_opt,
                name,
                *estimated_minutes,
                begin_index,
                end_index,
                &suffix,
            );
            let error = result.err();
            Ok(Some(project_command_outcome(kind, Vec::new(), error)))
        }
        CommandAction::Repeat {
            name,
            estimated_minutes,
            interval_days,
            start_time,
            deadline_time,
        } => {
            let mut lines = Vec::new();
            let result = match context.focused_task_id() {
                Some(parent_id) => estimated_work_seconds_from_minutes(*estimated_minutes)
                    .and_then(|estimated_work_seconds| {
                        context.create_repetition(CreateRepetitionInput {
                            parent_id,
                            name: name.clone(),
                            estimated_work_seconds,
                            interval_days: *interval_days,
                            start_time: *start_time,
                            deadline_time: *deadline_time,
                        })
                    })
                    .map(|ids| {
                        lines.extend(ids.iter().map(|id| format!("{id} {name}")));
                        context.set_focused_task_id(ids.first().copied());
                    }),
                None => Err(ApplicationError::InvalidInput {
                    field: "focus",
                    reason: "フォーカス中のタスクがありません",
                }),
            };
            Ok(Some(project_command_outcome(kind, lines, result.err())))
        }
        CommandAction::TimeExpression {
            kind: CommandKind::Appointment,
            values,
            ..
        } => {
            let now = context.last_synced_time();
            if let Some(start_time) =
                decide_time_values_with_policy(context.logical_date_time_policy(), values, &now)?
            {
                let focused_task_opt = context.focused_task()?;
                execute_make_appointment(&focused_task_opt, start_time)?;
            }
            Ok(Some(project_command_outcome(kind, Vec::new(), None)))
        }
        CommandAction::TimeExpression {
            kind: CommandKind::Start,
            values,
            ..
        } => {
            let now = context.last_synced_time();
            if let Some(start_time) =
                decide_time_values_with_policy(context.logical_date_time_policy(), values, &now)?
            {
                if let Some(task) = context.focused_task()? {
                    task.set_flexible_start_time(start_time)
                        .map_err(ApplicationError::TaskTree)?;
                }
            }
            Ok(Some(project_command_outcome(kind, Vec::new(), None)))
        }
        _ => Ok(None),
    }
}

pub(super) fn handle_breakdown_split_command<C: ProjectCommandContext + ?Sized>(
    command: &Command,
    context: &mut C,
) -> Result<Option<CommandOutcome>, ApplicationError> {
    let action = match command {
        Command::Action(action) => action,
        _ => return Ok(None),
    };
    let kind = command.kind();
    let mut lines = Vec::new();
    let mut reported_error = None;

    match action {
        CommandAction::TaskNames { names } => {
            if !names.is_empty() && !names.iter().any(|name| name.parse::<i64>().is_ok()) {
                let names = names.iter().map(String::as_str).collect::<Vec<_>>();
                match execute_breakdown(context, &names) {
                    Ok(Some(task_ids)) => append_project_lines(&mut lines, &task_ids, &names),
                    Ok(None) => {}
                    Err(error) => reported_error = Some(error),
                }
            }
        }
        CommandAction::Split { minutes, name } => {
            let focused_task = context.focused_task()?;
            match execute_split(context, &focused_task, name, *minutes) {
                Ok(Some(task_id)) => lines.push(format!("{task_id} {name}")),
                Ok(None) => {}
                Err(error) => reported_error = Some(error),
            }
        }
        CommandAction::NoArguments {
            kind: CommandKind::Wait,
            ..
        } => {
            if let Some(focused_task) = context.focused_task()? {
                let _result = focused_task
                    .set_is_on_other_side(true)
                    .map_err(ApplicationError::TaskTree);
            }
        }
        _ => return Ok(None),
    }

    Ok(Some(project_command_outcome(kind, lines, reported_error)))
}

pub(super) fn handle_task_attribute_command<C: TaskAttributeCommandContext + ?Sized>(
    command: &Command,
    context: &mut C,
) -> Result<Option<CommandOutcome>, HandlerError> {
    let kind = command.kind();

    match command {
        Command::Action(CommandAction::TimeExpression {
            kind: CommandKind::Deadline,
            values,
            ..
        }) => context.set_deadline(values)?,
        Command::Action(CommandAction::StringValue {
            kind: CommandKind::Rename,
            value,
            ..
        }) => context.rename(value)?,
        Command::Estimate { minutes } => context.set_estimate(*minutes)?,
        Command::Arrange {
            minutes,
            includes_zero_estimate,
        } => context.arrange(*minutes, *includes_zero_estimate)?,
        Command::Action(CommandAction::IntegerValue {
            kind: CommandKind::Actual,
            value,
            ..
        }) => context.set_actual(*value)?,
        Command::Action(CommandAction::IntegerValue {
            kind: CommandKind::Priority,
            value,
            ..
        }) => context.set_priority(*value)?,
        Command::Action(CommandAction::StringValue {
            kind: CommandKind::Category,
            value,
            ..
        }) => context.set_category(value)?,
        Command::Action(CommandAction::OptionalInteger {
            kind: CommandKind::Work,
            value,
            ..
        }) => context.add_work(*value)?,
        Command::Action(CommandAction::OptionalInteger {
            kind: CommandKind::WorkSlice,
            value,
            ..
        }) => context.complete_work_slice(*value)?,
        _ => return Ok(None),
    }

    Ok(Some(CommandOutcome::empty(kind)))
}

pub(super) fn handle_defer_command<C: DeferCommandContext + ?Sized>(
    command: &Command,
    context: &mut C,
) -> Result<Option<CommandOutcome>, ApplicationError> {
    let kind = command.kind();
    let reported_result = match command {
        Command::Defer { amount, unit } => Some(context.defer(*amount, unit)),
        Command::DeferOnDate(date) => Some(context.defer_on_date(date)),
        Command::Action(CommandAction::TimeExpression {
            kind: CommandKind::Defer,
            values,
            ..
        }) => Some(context.defer_expression(values)),
        Command::InteractiveShortcut(InteractiveShortcut::NextMorning) => {
            Some(context.defer_next_morning())
        }
        Command::InteractiveShortcut(InteractiveShortcut::NextWeek) => {
            Some(context.defer_next_week())
        }
        Command::InteractiveShortcut(InteractiveShortcut::DeferRoutine) => {
            Some(context.defer_routine().map_err(DeferCommandError::from))
        }
        Command::InteractiveShortcut(InteractiveShortcut::FiveYears) => {
            Some(context.defer_five_years())
        }
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::DeferRoutines,
            ..
        }) => {
            context.defer_all_frequent_routines()?;
            return Ok(Some(CommandOutcome::empty(kind)));
        }
        Command::Action(CommandAction::Escape { defer_expression }) => {
            if !context.prepare_escape()? {
                return Ok(Some(CommandOutcome::empty(kind)));
            }
            let Some(values) = defer_expression else {
                return Ok(Some(CommandOutcome::empty(kind)));
            };
            let result = context.defer_expression(values);
            return Ok(Some(outcome_from_reported_defer_result(kind, result)));
        }
        Command::Action(CommandAction::Extrude { step_days }) => {
            context.extrude(*step_days)?;
            return Ok(Some(CommandOutcome::empty(kind)));
        }
        Command::Action(CommandAction::ClearOrGather { kind, values, .. }) => {
            context.clear_or_gather(*kind, values)?;
            return Ok(Some(CommandOutcome::empty(command.kind())));
        }
        _ => return Ok(None),
    };

    Ok(reported_result.map(|result| outcome_from_reported_defer_result(kind, result)))
}

pub(super) fn handle_finish_placement_command<C: FinishPlacementCommandContext + ?Sized>(
    command: &Command,
    context: &mut C,
) -> Result<Option<CommandOutcome>, HandlerError> {
    let kind = command.kind();
    let mut semantic_display = None;

    match command {
        Command::Action(CommandAction::Finish { values }) => {
            let Some(focused_task) = context.focused_task()? else {
                return Ok(Some(CommandOutcome::semantic_empty(kind)));
            };
            if focused_task
                .has_undone_children()
                .map_err(ApplicationError::TaskTree)?
            {
                semantic_display = Some(DisplayModel::Tree(context.show_focused_tree()?));
            } else {
                let now = context.last_synced_time();
                let finished_at = decide_finish_time_values_with_policy(
                    context.placement_policy(),
                    values,
                    &now,
                )?
                .ok_or_else(|| {
                    HandlerError::Parse(CommandParseError::new(
                        "終",
                        "finished_at",
                        "日時が不正です",
                        "終 [今|HH:MM[:SS] [日付]]",
                    ))
                })?;
                let measured = values
                    .is_empty()
                    .then(|| now - context.focus_started_datetime());
                let minute = Duration::minutes(1);
                let additional_actual_work_seconds = measured
                    .filter(|elapsed| *elapsed >= minute)
                    .map_or(0, |elapsed| elapsed.num_seconds());
                let exclude_from_duration_statistics =
                    measured.is_some_and(|elapsed| elapsed <= minute);
                let input = CompleteTaskInput {
                    task_id: focused_task.get_id().map_err(ApplicationError::TaskTree)?,
                    finished_at,
                    additional_actual_work_seconds,
                    expected_actual_work_seconds: None,
                };
                match context.complete_focused_task(input, exclude_from_duration_statistics) {
                    Ok(next_focus_task_id) => {
                        context.set_focused_task_id(next_focus_task_id);
                    }
                    Err(ApplicationError::HasUndoneChildren(_)) => {
                        semantic_display = Some(DisplayModel::Tree(context.show_focused_tree()?));
                    }
                    Err(error) => return Err(error.into()),
                }
            }
        }
        Command::Action(CommandAction::Pack { last, preview }) => {
            let now = context.last_synced_time();
            let first = context.placement_policy().try_logical_date(now)?;
            let last = match last {
                None => crate::application::pack_use_case::default_last_date_with_policy(
                    context.placement_policy(),
                    now,
                )?,
                Some(raw) => pack_last_date(*raw, first)?,
            };
            let plan = context.pack(last, *preview)?;
            semantic_display = Some(DisplayModel::Pack(pack_display(
                plan, first, last, *preview,
            )));
        }
        Command::Action(CommandAction::NoArguments {
            kind: CommandKind::Flatten,
            ..
        }) => {
            semantic_display = Some(DisplayModel::Flatten(flatten_display(context.flatten()?)));
        }
        _ => return Ok(None),
    }

    let mut outcome = match semantic_display {
        Some(display) => {
            let mut outcome = CommandOutcome::empty(kind);
            outcome.display = display;
            outcome
        }
        None => CommandOutcome::semantic_empty(kind),
    };
    if matches!(command, Command::Action(CommandAction::Finish { .. })) {
        outcome.focus_session_effect = FocusSessionEffect::RestoreSelectionIfFocusChanged;
    }
    Ok(Some(outcome))
}

fn pack_last_date(raw: PackDate, today: NaiveDate) -> Result<NaiveDate, HandlerError> {
    let error = || {
        HandlerError::Parse(CommandParseError::new(
            "詰",
            "最終日",
            "今日から28日以内の実在する日付を指定してください",
            super::command::PACK_USAGE,
        ))
    };
    let date = match raw {
        PackDate::MonthDay(month, day) => {
            let year = today.year() + i32::from((month, day) < (today.month(), today.day()));
            NaiveDate::from_ymd_opt(year, month, day).ok_or_else(error)?
        }
        PackDate::Date(date) => date,
    };
    if !(0..DAYS).contains(&(date - today).num_days()) {
        return Err(error());
    }
    Ok(date)
}

pub(super) fn pack_display(
    mut plan: Plan,
    first: NaiveDate,
    last: NaiveDate,
    preview: bool,
) -> PackDisplay {
    let loads = first
        .iter_days()
        .take(DAYS as usize)
        .filter_map(|date| {
            let before = plan.before.get(&date).copied();
            let after = plan.after.get(&date).copied();
            (date <= last || before != after).then_some((date, before, after))
        })
        .collect();
    PackDisplay {
        first,
        last,
        preview,
        loads,
        rows: plan
            .moves
            .into_iter()
            .map(|packed| PackRow {
                source_date: packed.source_date,
                target_date: packed.target_date,
                work_seconds: packed.work_seconds,
                priority: packed.priority,
                task_id: packed.task_id,
                name: packed.name,
                parent: plan
                    .parent_deferrals
                    .remove(&packed.task_id)
                    .map(|p| (p.pending_until, p.task_id, p.name)),
            })
            .collect(),
    }
}

fn flatten_display(result: FlattenResult) -> FlattenDisplay {
    FlattenDisplay {
        rows: result
            .flattened_tasks
            .into_iter()
            .map(|flattened| FlattenRow {
                source_date: flattened.source_date,
                target_date: flattened.target_date,
                work_seconds: flattened.work_seconds,
                priority: flattened.priority,
                task_id: flattened.task_id,
                name: flattened.name,
            })
            .collect(),
        overflowed_task_count: result.overflowed_task_count,
        overflowed_work_seconds: result.overflowed_work_seconds,
        had_overload: result.had_overload,
        unresolved_days: result
            .unresolved_overloads
            .into_iter()
            .map(|unresolved| FlattenUnresolvedDay {
                date: unresolved.date,
                excess_work_seconds: unresolved.excess_work_seconds,
                reasons: unresolved
                    .reasons
                    .into_iter()
                    .map(|summary| FlattenReasonSummary {
                        reason: match summary.reason {
                            UnresolvedReason::FixedStart => FlattenReason::FixedStart,
                            UnresolvedReason::OnOtherSide => FlattenReason::OnOtherSide,
                            UnresolvedReason::CrossesLogicalDate => {
                                FlattenReason::CrossesLogicalDate
                            }
                            UnresolvedReason::ExceedsDailyCapacity => {
                                FlattenReason::ExceedsDailyCapacity
                            }
                            UnresolvedReason::OwnDeadline => FlattenReason::OwnDeadline,
                            UnresolvedReason::RelatedDeadline => FlattenReason::RelatedDeadline,
                            UnresolvedReason::Other => FlattenReason::Other,
                        },
                        task_count: summary.task_count,
                        representative_task_id: summary.representative_task_id,
                        representative_task_name: summary.representative_task_name,
                    })
                    .collect(),
            })
            .collect(),
    }
}

#[cfg(test)]
pub(super) fn decide_finish_time_values(
    values: &[String],
    now: &DateTime<Local>,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    decide_finish_time_values_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        values,
        now,
    )
}

pub(super) fn decide_finish_time_values_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    values: &[String],
    now: &DateTime<Local>,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    let hhmmss_reg = Regex::new(r"^(\d{1,2}):(\d{1,2})(?::(\d{1,2}))?$").unwrap();
    let yyyymmdd_reg = Regex::new(r"^\d{2,4}/\d{1,2}/\d{1,2}$").unwrap();
    let mmdd_reg = Regex::new(r"^\d{1,2}/\d{1,2}$").unwrap();
    let days_of_week = ["月", "火", "水", "木", "金", "土", "日"];

    let build_finish_time = |hhmmss: &str,
                             date: Option<&String>|
     -> Result<Option<DateTime<Local>>, ApplicationError> {
        let Some(captures) = hhmmss_reg.captures(hhmmss) else {
            return Ok(None);
        };
        let Some(hours) = captures[1].parse::<u32>().ok() else {
            return Ok(None);
        };
        let Some(minutes) = captures[2].parse::<u32>().ok() else {
            return Ok(None);
        };
        let Some(seconds) = captures
            .get(3)
            .map(|value| value.as_str().parse().ok())
            .unwrap_or(Some(0))
        else {
            return Ok(None);
        };
        let mut time_values = vec![format!("{hours}:{minutes}")];
        if let Some(date) = date {
            time_values.push(date.clone());
        }
        let Some(naive_datetime) =
            decide_naive_datetime_values_with_policy(policy, &time_values, now, seconds)?
        else {
            return Ok(None);
        };
        resolve_date_and_time(naive_datetime.date(), naive_datetime.time()).map(Some)
    };

    match values {
        [] => Ok(Some(*now)),
        [value] if matches!(value.as_str(), "今" | "now") => Ok(Some(*now)),
        [time] if hhmmss_reg.is_match(time) => build_finish_time(time, None),
        [time, date]
            if hhmmss_reg.is_match(time)
                && (yyyymmdd_reg.is_match(date)
                    || mmdd_reg.is_match(date)
                    || date.starts_with('明')
                    || days_of_week.contains(&date.as_str())) =>
        {
            build_finish_time(time, Some(date))
        }
        _ => Ok(None),
    }
}

fn project_command_outcome(
    kind: CommandKind,
    lines: Vec<String>,
    reported_error: Option<ApplicationError>,
) -> CommandOutcome {
    let mut messages = lines
        .into_iter()
        .map(|text| DisplayModel::Message {
            level: MessageLevel::Plain,
            text,
        })
        .collect::<Vec<_>>();
    if let Some(error) = reported_error {
        messages.push(DisplayModel::Message {
            level: MessageLevel::Error,
            text: format!("操作エラー: {error}"),
        });
    }

    let mut outcome = CommandOutcome::empty(kind);
    outcome.display = DisplayModel::Sequence(messages);
    outcome
}

fn append_project_lines(lines: &mut Vec<String>, task_ids: &[Uuid], task_names: &[&str]) {
    lines.extend(
        task_ids
            .iter()
            .zip(task_names)
            .map(|(task_id, task_name)| format!("{task_id} {task_name}")),
    );
}

fn outcome_from_reported_defer_result(
    kind: CommandKind,
    result: Result<(), DeferCommandError>,
) -> CommandOutcome {
    let mut outcome = CommandOutcome::empty(kind);
    if let Err(error) = result {
        outcome.display = DisplayModel::Message {
            level: MessageLevel::Error,
            text: error.to_string(),
        };
    }
    outcome
}

fn execute_start_new_project<C: ProjectCommandContext + ?Sized>(
    context: &mut C,
    kind: CommandKind,
    name: &str,
    estimated_work_minutes_opt: Option<i64>,
) -> Result<(), ApplicationError> {
    validate_task_name(name, "name")?;
    let estimated_work_seconds = estimated_work_minutes_opt
        .map(estimated_work_seconds_from_minutes)
        .transpose()?;
    let now = context.last_synced_time();
    let pending_until = match kind {
        CommandKind::NewProject => Some(
            TaskCreationDay::SevenDaysLater
                .pending_until_with_policy(now, context.logical_date_time_policy())?,
        ),
        CommandKind::HobbyProject => Some(
            context
                .logical_date_time_policy()
                .try_next_logical_date_start(now)?
                .checked_add_signed(Duration::days(HOBBY_PROJECT_INITIAL_DEFER_DAYS - 1))
                .ok_or(ApplicationError::LogicalDateOutOfRange {
                    operation: "next_logical_date_start",
                    datetime: now,
                })?,
        ),
        CommandKind::UnplannedProject => None,
        _ => unreachable!("only project creation commands are handled here"),
    };
    let task_id = context.create_task(CreateTaskInput {
        name: name.to_string(),
        estimated_work_seconds,
        pending_until,
    })?;
    context.set_focused_task_id(Some(task_id));
    Ok(())
}

fn execute_make_appointment(
    focused_task_opt: &Option<TaskHandle>,
    start_time: DateTime<Local>,
) -> Result<(), ApplicationError> {
    if let Some(task) = focused_task_opt {
        task.make_appointment(start_time)
            .map_err(ApplicationError::TaskTree)?;
    }
    Ok(())
}

fn execute_breakdown_sequentially<C: ProjectCommandContext + ?Sized>(
    context: &mut C,
    focused_task_opt: &Option<TaskHandle>,
    name: &str,
    estimated_work_minutes: i64,
    begin_index: u64,
    end_index: u64,
    suffix: &str,
) -> Result<Option<Uuid>, ApplicationError> {
    validate_task_name(name, "name")?;
    let estimated_work_seconds = estimated_work_seconds_from_minutes(estimated_work_minutes)?;

    if let Some(focused_task) = focused_task_opt {
        let grand_child_task = focused_task
            .create_sequential_children(
                name,
                estimated_work_seconds,
                begin_index,
                end_index,
                suffix,
                |child_name| context.create_task_attr(child_name),
            )
            .map_err(ApplicationError::TaskTree)?;
        let grand_child_task_id = grand_child_task
            .get_id()
            .map_err(ApplicationError::TaskTree)?;
        context.set_focused_task_id(Some(grand_child_task_id));
        return Ok(Some(grand_child_task_id));
    }
    Ok(None)
}

fn inherited_pending_until(
    task: &TaskHandle,
    now: DateTime<Local>,
) -> Result<Option<DateTime<Local>>, TaskTreeError> {
    if task.get_status()? != Status::Pending {
        return Ok(None);
    }
    if task.get_orig_status()? == Status::Pending {
        let pending_until = task.get_pending_until()?;
        if pending_until >= now {
            return Ok(Some(pending_until));
        }
    }
    let start_time = task.get_start_time()?;
    Ok((start_time > now).then_some(start_time))
}

fn execute_breakdown<C: ProjectCommandContext + ?Sized>(
    context: &mut C,
    new_task_names: &[&str],
) -> Result<Option<Vec<Uuid>>, ApplicationError> {
    let Some(parent_id) = context.focused_task_id() else {
        return Ok(None);
    };
    let pending_until = match context.focused_task()? {
        Some(task) => inherited_pending_until(&task, context.last_synced_time())
            .map_err(ApplicationError::TaskTree)?,
        None => None,
    };
    let names = new_task_names
        .iter()
        .map(|name| (*name).to_string())
        .collect::<Vec<_>>();
    let task_ids = context.breakdown_task(BreakdownTaskInput {
        parent_id,
        names,
        pending_until,
    })?;
    context.set_focused_task_id(task_ids.last().copied());
    Ok(Some(task_ids))
}

fn execute_split<C: ProjectCommandContext + ?Sized>(
    context: &mut C,
    focused_task_opt: &Option<TaskHandle>,
    new_task_name: &str,
    splitted_work_minutes: i64,
) -> Result<Option<Uuid>, ApplicationError> {
    validate_task_name(new_task_name, "name")?;

    let Some(focused_task) = focused_task_opt else {
        return Ok(None);
    };
    let focused_estimated_work_seconds = focused_task
        .get_estimated_work_seconds()
        .map_err(ApplicationError::TaskTree)?;
    let splitted_work_seconds = if splitted_work_minutes > 0 {
        min(
            estimated_work_seconds_from_minutes(splitted_work_minutes)?,
            focused_estimated_work_seconds,
        )
    } else {
        let retained_work_minutes =
            splitted_work_minutes
                .checked_abs()
                .ok_or(ApplicationError::InvalidInput {
                    field: "splitted_work_minutes",
                    reason: "absolute value is too large",
                })?;
        let retained_work_seconds = estimated_work_seconds_from_minutes(retained_work_minutes)?;
        if focused_estimated_work_seconds > retained_work_seconds {
            focused_estimated_work_seconds - retained_work_seconds
        } else {
            0
        }
    };

    let pending_until = inherited_pending_until(focused_task, context.last_synced_time())
        .map_err(ApplicationError::TaskTree)?;
    focused_task
        .set_estimated_work_seconds(focused_estimated_work_seconds - splitted_work_seconds)
        .map_err(ApplicationError::TaskTree)?;

    let mut new_task_attr = context.create_task_attr(new_task_name);
    new_task_attr.set_estimated_work_seconds(splitted_work_seconds);
    if let Some(deadline_time) = focused_task
        .get_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?
    {
        new_task_attr
            .set_deadline_time_opt(Some(deadline_time))
            .map_err(ApplicationError::TaskTree)?;
    }
    if let Some(pending_until) = pending_until {
        new_task_attr.set_orig_status(Status::Pending);
        new_task_attr.set_pending_until(pending_until);
    }

    let new_task = focused_task
        .create_child(new_task_attr)
        .map_err(ApplicationError::TaskTree)?;
    let new_task_id = new_task.get_id().map_err(ApplicationError::TaskTree)?;
    context.set_focused_task_id(Some(new_task_id));
    Ok(Some(new_task_id))
}

#[cfg(test)]
pub(super) fn decide_time_values(
    values: &[String],
    now: &DateTime<Local>,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    decide_time_values_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        values,
        now,
    )
}

pub(super) fn decide_time_values_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    values: &[String],
    now: &DateTime<Local>,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    let Some(naive_datetime) = decide_naive_datetime_values_with_policy(policy, values, now, 0)?
    else {
        return Ok(None);
    };
    resolve_date_and_time(naive_datetime.date(), naive_datetime.time()).map(Some)
}

#[cfg(test)]
fn decide_naive_datetime_values(
    values: &[String],
    now: &DateTime<Local>,
    seconds: u32,
) -> Result<Option<NaiveDateTime>, ApplicationError> {
    decide_naive_datetime_values_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        values,
        now,
        seconds,
    )
}

fn decide_naive_datetime_values_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    values: &[String],
    now: &DateTime<Local>,
    seconds: u32,
) -> Result<Option<NaiveDateTime>, ApplicationError> {
    let Some(start_hhmm_str) = values.first() else {
        return Ok(None);
    };
    let start_date_str = values.get(1).map_or("dummy", String::as_str);
    let hhmm_reg = Regex::new(r"^(\d{1,2}):(\d{1,2})$").unwrap();
    let Some(captures) = hhmm_reg.captures(start_hhmm_str) else {
        return Ok(None);
    };
    let (Some(hh), Some(mm)) = (
        captures[1].parse::<u32>().ok(),
        captures[2].parse::<u32>().ok(),
    ) else {
        return Ok(None);
    };
    let Some(time) = NaiveTime::from_hms_opt(hh, mm, seconds) else {
        return Ok(None);
    };
    let yyyymmdd_reg = Regex::new(r"^(\d{2,4})/(\d{1,2})/(\d{1,2})$").unwrap();
    let mmdd_reg = Regex::new(r"^(\d{1,2})/(\d{1,2})$").unwrap();

    if let Some(captures) = yyyymmdd_reg.captures(start_date_str) {
        let (Some(raw_year), Some(month), Some(day)) = (
            captures[1].parse::<i32>().ok(),
            captures[2].parse::<u32>().ok(),
            captures[3].parse::<u32>().ok(),
        ) else {
            return Ok(None);
        };
        let year = if raw_year < 100 {
            raw_year + 2000
        } else {
            raw_year
        };
        let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
            return Ok(None);
        };
        return Ok(Some(date.and_time(time)));
    }
    if let Some(captures) = mmdd_reg.captures(start_date_str) {
        let (Some(month), Some(day)) = (
            captures[1].parse::<u32>().ok(),
            captures[2].parse::<u32>().ok(),
        ) else {
            return Ok(None);
        };
        let Some(mut date) = NaiveDate::from_ymd_opt(now.year(), month, day) else {
            return Ok(None);
        };
        let mut answer = date.and_time(time);
        if answer < now.naive_local() {
            let next_year =
                now.year()
                    .checked_add(1)
                    .ok_or(ApplicationError::LogicalDateOutOfRange {
                        operation: "upcoming_calendar_date",
                        datetime: *now,
                    })?;
            let Some(next_date) = NaiveDate::from_ymd_opt(next_year, month, day) else {
                return Ok(None);
            };
            date = next_date;
            answer = date.and_time(time);
        }
        return Ok(Some(answer));
    }
    if start_date_str.starts_with('明') {
        let next_day = policy.try_next_logical_date_start(*now)?;
        return Ok(Some(next_day.date_naive().and_time(time)));
    }
    let days_of_week = ["月", "火", "水", "木", "金", "土", "日"];
    if days_of_week.contains(&start_date_str) {
        let next_logical_date_start = policy.try_next_logical_date_start(*now)?;
        let logical_date = policy.try_logical_date(*now)?;
        let current_index = logical_date.weekday().num_days_from_monday() as usize;
        let target_index = days_of_week
            .iter()
            .position(|day| day == &start_date_str)
            .unwrap();
        let difference = (7 + target_index - current_index) % 7;
        let days = if difference == 0 {
            7
        } else {
            difference as i64
        };
        let Some(target_date) = next_logical_date_start
            .date_naive()
            .checked_add_days(Days::new((days - 1) as u64))
        else {
            return Err(ApplicationError::LogicalDateOutOfRange {
                operation: "weekday_date",
                datetime: *now,
            });
        };
        return Ok(Some(target_date.and_time(time)));
    }
    Ok(Some(now.date_naive().and_time(time)))
}

fn resolve_date_and_time(
    date: NaiveDate,
    time: NaiveTime,
) -> Result<DateTime<Local>, ApplicationError> {
    try_local_date_and_time(date, time)
}

#[cfg(test)]
mod datetime_resolution_tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone, Timelike};

    #[test]
    fn 完了時刻は指定秒を含むnaive日時を構築してから1回だけlocal変換する() {
        let now = Local.with_ymd_and_hms(2026, 10, 30, 12, 0, 0).unwrap();
        let date_values = ["1:30".to_string(), "2026/11/1".to_string()];
        let expected_naive = NaiveDate::from_ymd_opt(2026, 11, 1)
            .unwrap()
            .and_hms_opt(1, 30, 45)
            .unwrap();

        let naive = decide_naive_datetime_values(&date_values, &now, 45)
            .expect("date resolution must succeed")
            .expect("explicit date and time must resolve to a naive datetime");
        let localized =
            decide_finish_time_values(&["1:30:45".to_string(), "2026/11/1".to_string()], &now)
                .expect("application local datetime resolution must succeed")
                .expect("the local datetime must be Single in the test timezone");

        assert_eq!(naive, expected_naive);
        assert_eq!(naive.second(), 45);
        assert_eq!(localized.naive_local(), expected_naive);
        assert_eq!(localized.second(), 45);
    }
}

#[cfg(test)]
mod task_generation_context_tests {
    use super::*;
    use chrono::TimeZone;
    use std::collections::VecDeque;

    struct FixedIdentityProjectCommandContext {
        now: DateTime<Local>,
        next_ids: VecDeque<Uuid>,
        focused_task_id_opt: Option<Uuid>,
        created_task_inputs: Vec<CreateTaskInput>,
        created_task_attr_names: Vec<String>,
        focused_task_updates: Vec<Option<Uuid>>,
    }

    impl FixedIdentityProjectCommandContext {
        fn new(now: DateTime<Local>, next_ids: impl IntoIterator<Item = Uuid>) -> Self {
            Self {
                now,
                next_ids: next_ids.into_iter().collect(),
                focused_task_id_opt: None,
                created_task_inputs: Vec::new(),
                created_task_attr_names: Vec::new(),
                focused_task_updates: Vec::new(),
            }
        }
    }

    impl ProjectCommandContext for FixedIdentityProjectCommandContext {
        fn last_synced_time(&self) -> DateTime<Local> {
            self.now
        }

        fn focused_task(&mut self) -> Result<Option<TaskHandle>, ApplicationError> {
            unreachable!("this contract test passes the focused task explicitly")
        }

        fn create_task(&mut self, input: CreateTaskInput) -> Result<Uuid, ApplicationError> {
            self.created_task_inputs.push(input);
            Ok(self
                .next_ids
                .pop_front()
                .expect("the fixed identity sequence must cover every created task"))
        }

        fn breakdown_task(
            &mut self,
            _input: BreakdownTaskInput,
        ) -> Result<Vec<Uuid>, ApplicationError> {
            unreachable!("this contract test exercises direct child creation")
        }

        fn create_task_attr(&mut self, name: &str) -> TaskAttr {
            self.created_task_attr_names.push(name.to_string());
            TaskAttr::with_identity(
                name,
                self.next_ids
                    .pop_front()
                    .expect("the fixed identity sequence must cover every created task"),
                self.now,
            )
        }

        fn create_repetition(
            &mut self,
            _input: CreateRepetitionInput,
        ) -> Result<Vec<Uuid>, ApplicationError> {
            unreachable!("this contract test does not create repetitions")
        }

        fn focused_task_id(&self) -> Option<Uuid> {
            self.focused_task_id_opt
        }

        fn set_focused_task_id(&mut self, task_id_opt: Option<Uuid>) {
            self.focused_task_id_opt = task_id_opt;
            self.focused_task_updates.push(task_id_opt);
        }

        fn completed_task_report(
            &mut self,
            _logical_date: NaiveDate,
        ) -> Result<CompletedTaskReportDisplay, ApplicationError> {
            Ok(CompletedTaskReportDisplay::empty())
        }
    }

    fn task(name: &str, id: u128, now: DateTime<Local>) -> TaskHandle {
        TaskHandle::with_identity(name, Uuid::from_u128(id), now)
            .expect("test task creation must succeed")
    }

    #[test]
    fn project作成は対象の論理日を算出できない場合に副作用なくerrorを返す() {
        let local_datetime = chrono::NaiveDate::MAX
            .and_hms_opt(6, 0, 0)
            .expect("maximum date at 06:00 must be valid");
        let now = Local
            .from_local_datetime(&local_datetime)
            .single()
            .expect("maximum local date at 06:00 must be unambiguous");
        let unused_id = Uuid::from_u128(100);
        let mut context = FixedIdentityProjectCommandContext::new(now, [unused_id]);
        let command = Command::Action(CommandAction::NewProject {
            kind: CommandKind::NewProject,
            canonical_name: "新",
            name: "project".to_string(),
            estimated_minutes: Some(30),
        });

        let actual = handle_project_command(&command, &mut context);

        assert_eq!(
            actual,
            Err(ApplicationError::LogicalDateOutOfRange {
                operation: "task_creation_logical_date",
                datetime: now,
            })
        );
        assert!(context.created_task_inputs.is_empty());
        assert!(context.created_task_attr_names.is_empty());
        assert_eq!(context.next_ids, [unused_id]);
        assert_eq!(context.focused_task_id_opt, None);
        assert!(context.focused_task_updates.is_empty());
    }

    #[test]
    fn splitはcontextが供給するidentityで子taskを生成する() {
        let now = Local.with_ymd_and_hms(2026, 8, 19, 12, 34, 56).unwrap();
        let child_id = Uuid::from_u128(101);
        let root = task("root", 1, now);
        root.set_estimated_work_seconds(90 * 60).unwrap();
        let mut context = FixedIdentityProjectCommandContext::new(now, [child_id]);

        let actual = execute_split(&mut context, &Some(root.clone()), "child", 30)
            .expect("split must succeed")
            .expect("split must create a child");

        let child = root.get_children().unwrap().remove(0);
        assert_eq!(actual, child_id);
        assert_eq!(child.get_id().unwrap(), child_id);
        assert_eq!(child.get_create_time().unwrap(), now);
        assert_eq!(context.focused_task_id(), Some(child_id));
        assert!(context.next_ids.is_empty());
    }

    #[test]
    fn sequentialは実生成順にcontextのidentityを消費して同じ時刻を共有する() {
        let now = Local.with_ymd_and_hms(2026, 8, 19, 12, 34, 56).unwrap();
        let creation_order_ids = [
            Uuid::from_u128(201),
            Uuid::from_u128(202),
            Uuid::from_u128(203),
        ];
        let root = task("root", 1, now);
        let mut context =
            FixedIdentityProjectCommandContext::new(now, creation_order_ids.iter().copied());

        let actual =
            execute_breakdown_sequentially(&mut context, &Some(root.clone()), "step", 10, 1, 3, "")
                .expect("sequential creation must succeed")
                .expect("sequential creation must return the deepest child");

        let step_3 = root.get_children().unwrap().remove(0);
        let step_2 = step_3.get_children().unwrap().remove(0);
        let step_1 = step_2.get_children().unwrap().remove(0);
        for (task, expected_name, expected_id) in [
            (&step_3, "step 3", creation_order_ids[0]),
            (&step_2, "step 2", creation_order_ids[1]),
            (&step_1, "step 1", creation_order_ids[2]),
        ] {
            assert_eq!(task.get_name().unwrap(), expected_name);
            assert_eq!(task.get_id().unwrap(), expected_id);
            assert_eq!(task.get_create_time().unwrap(), now);
        }
        assert_eq!(actual, creation_order_ids[2]);
        assert_eq!(context.focused_task_id(), Some(creation_order_ids[2]));
        assert!(context.next_ids.is_empty());
    }
}

#[cfg(test)]
mod configured_finish_date_tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn 分精度境界の明日の早朝入力は対象civil日付の時計時刻を維持する() {
        let policy = crate::entity::datetime::LogicalDateTimePolicy::with_start_of_day_time(
            NaiveTime::from_hms_opt(1, 30, 0).unwrap(),
            -360,
        );
        for (hour, minute, expected_day) in [(1, 29, 11), (1, 30, 12)] {
            let now = Local
                .with_ymd_and_hms(2030, 1, 11, hour, minute, 0)
                .single()
                .unwrap();
            let values = vec!["00:15".to_string(), "明".to_string()];
            let expected = Local
                .with_ymd_and_hms(2030, 1, expected_day, 0, 15, 0)
                .single()
                .unwrap();
            assert_eq!(
                decide_time_values_with_policy(policy, &values, &now).unwrap(),
                Some(expected)
            );
            assert_eq!(
                decide_finish_time_values_with_policy(policy, &values, &now).unwrap(),
                Some(expected)
            );
        }
    }
}
