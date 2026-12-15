use crate::application::task_use_case::{
    estimated_work_seconds_from_minutes, validate_task_name, ApplicationError,
};
use crate::entity::task::{read_project_category, ProjectCategory};
use chrono::{NaiveDate, NaiveTime, Weekday};
use regex::Regex;
use std::path::PathBuf;
use uuid::Uuid;

use super::cli_syntax::{is_defer_day_unit, split_amount_and_unit, tokenize, tokenize_with_prefix};

pub(super) const PACK_USAGE: &str = "詰 [最終日] [試算]";
pub(super) const DEADLINE_USAGE: &str = "〆 <日付または時刻> [時刻または日付]";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ParseMode {
    Interactive,
    NonInteractive,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CommandKind {
    Noop,
    NewProject,
    HobbyProject,
    UnplannedProject,
    Sequential,
    Repeat,
    Appointment,
    Start,
    Tree,
    Ancestor,
    Root,
    Leaves,
    ShowAll,
    Completed,
    Tail,
    Today,
    NonRepetitive,
    Calendar,
    Band,
    RoutineLoad,
    Focus,
    Pick,
    Open,
    Timer,
    Obsidian,
    Unfocus,
    Parent,
    Children,
    Deepest,
    NextUp,
    Breakdown,
    Split,
    Wait,
    Deadline,
    Estimate,
    Arrange,
    Actual,
    Priority,
    Rename,
    Category,
    Work,
    WorkSlice,
    TuckAway,
    Defer,
    DeferRoutines,
    Escape,
    Flatten,
    Pack,
    Extrude,
    Clear,
    Gather,
    Finish,
    FocusHighest,
    FocusLowest,
    Backup,
    BackupVerify,
    Restore,
    RestoreCurrent,
    Verify,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CommandDefinition {
    kind: CommandKind,
    canonical_name: &'static str,
    usage: &'static str,
    minimum_arguments: usize,
    maximum_arguments: Option<usize>,
}

impl CommandDefinition {
    const fn new(
        kind: CommandKind,
        canonical_name: &'static str,
        usage: &'static str,
        minimum_arguments: usize,
        maximum_arguments: Option<usize>,
    ) -> Self {
        Self {
            kind,
            canonical_name,
            usage,
            minimum_arguments,
            maximum_arguments,
        }
    }

    fn validate_argument_count(self, arguments: &[String]) -> Result<(), CommandParseError> {
        let has_enough = arguments.len() >= self.minimum_arguments;
        let has_no_excess = self
            .maximum_arguments
            .is_none_or(|maximum| arguments.len() <= maximum);
        if has_enough && has_no_excess {
            Ok(())
        } else {
            Err(parse_error(
                self.canonical_name,
                "arguments",
                "引数の個数が正しくありません",
                self.usage,
            ))
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Command {
    Noop,
    Estimate {
        minutes: i64,
    },
    Focus {
        task_id: Uuid,
    },
    Arrange {
        minutes: Option<i64>,
        includes_zero_estimate: bool,
    },
    TuckAway,
    Defer {
        amount: i64,
        unit: String,
    },
    DeferOnDate(DeferDate),
    ShowAll {
        pattern: Option<String>,
    },
    Completed {
        date: Option<String>,
    },
    Backup {
        snapshot_directory: PathBuf,
    },
    BackupVerify {
        snapshot_directory: PathBuf,
    },
    Restore {
        snapshot_directory: PathBuf,
        destination_directory: PathBuf,
    },
    RestoreCurrent {
        snapshot_directory: PathBuf,
        pre_backup_directory: PathBuf,
    },
    InteractiveShortcut(InteractiveShortcut),
    Action(CommandAction),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum DeferDate {
    Tomorrow,
    Weekday(Weekday),
    MonthDay(String),
    CalendarDate(NaiveDate),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InteractiveShortcut {
    NextMorning,
    NextWeek,
    DeferRoutine,
    FiveYears,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PackDate {
    MonthDay(u32, u32),
    Date(NaiveDate),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum CommandAction {
    Pack {
        last: Option<PackDate>,
        preview: bool,
    },
    NoArguments {
        kind: CommandKind,
        canonical_name: &'static str,
    },
    TimerForget,
    NewProject {
        kind: CommandKind,
        canonical_name: &'static str,
        name: String,
        estimated_minutes: Option<i64>,
    },
    Sequential {
        name: String,
        estimated_minutes: i64,
        begin_index: i64,
        end_index: i64,
        suffix: Option<String>,
    },
    Repeat {
        name: String,
        estimated_minutes: i64,
        interval_days: i64,
        start_time: Option<NaiveTime>,
        deadline_time: Option<NaiveTime>,
    },
    TimeExpression {
        kind: CommandKind,
        canonical_name: &'static str,
        values: Vec<String>,
    },
    OptionalPattern {
        kind: CommandKind,
        canonical_name: &'static str,
        pattern: Option<String>,
    },
    Pick {
        task_id: Option<Uuid>,
    },
    TaskWithEstimate {
        kind: CommandKind,
        canonical_name: &'static str,
        name: String,
        estimated_minutes: Option<i64>,
    },
    TaskNames {
        names: Vec<String>,
    },
    Split {
        minutes: i64,
        name: String,
    },
    StringValue {
        kind: CommandKind,
        canonical_name: &'static str,
        value: String,
    },
    IntegerValue {
        kind: CommandKind,
        canonical_name: &'static str,
        value: i64,
    },
    OptionalInteger {
        kind: CommandKind,
        canonical_name: &'static str,
        value: Option<i64>,
    },
    Escape {
        defer_expression: Option<Vec<String>>,
    },
    Extrude {
        step_days: Option<u16>,
    },
    ClearOrGather {
        kind: CommandKind,
        canonical_name: &'static str,
        values: Vec<String>,
    },
    Finish {
        values: Vec<String>,
    },
    FocusMode {
        kind: CommandKind,
        canonical_name: &'static str,
        recent_days: Option<i64>,
    },
}

impl Command {
    pub(super) fn is_pack_preview(&self) -> bool {
        matches!(
            self,
            Self::Action(CommandAction::Pack { preview: true, .. })
        )
    }

    pub(super) fn kind(&self) -> CommandKind {
        match self {
            Self::Noop => CommandKind::Noop,
            Self::Estimate { .. } => CommandKind::Estimate,
            Self::Focus { .. } => CommandKind::Focus,
            Self::Arrange { .. } => CommandKind::Arrange,
            Self::TuckAway => CommandKind::TuckAway,
            Self::Defer { .. } | Self::DeferOnDate(_) => CommandKind::Defer,
            Self::ShowAll { .. } => CommandKind::ShowAll,
            Self::Completed { .. } => CommandKind::Completed,
            Self::Backup { .. } => CommandKind::Backup,
            Self::BackupVerify { .. } => CommandKind::BackupVerify,
            Self::Restore { .. } => CommandKind::Restore,
            Self::RestoreCurrent { .. } => CommandKind::RestoreCurrent,
            Self::InteractiveShortcut(InteractiveShortcut::DeferRoutine) => {
                CommandKind::DeferRoutines
            }
            Self::InteractiveShortcut(_) => CommandKind::Defer,
            Self::Action(action) => action.kind(),
        }
    }
}

impl CommandAction {
    fn kind(&self) -> CommandKind {
        match self {
            Self::NoArguments { kind, .. }
            | Self::NewProject { kind, .. }
            | Self::TimeExpression { kind, .. }
            | Self::OptionalPattern { kind, .. }
            | Self::TaskWithEstimate { kind, .. }
            | Self::StringValue { kind, .. }
            | Self::IntegerValue { kind, .. }
            | Self::OptionalInteger { kind, .. }
            | Self::ClearOrGather { kind, .. }
            | Self::FocusMode { kind, .. } => *kind,
            Self::Pack { .. } => CommandKind::Pack,
            Self::TimerForget => CommandKind::Timer,
            Self::Sequential { .. } => CommandKind::Sequential,
            Self::Repeat { .. } => CommandKind::Repeat,
            Self::Pick { .. } => CommandKind::Pick,
            Self::TaskNames { .. } => CommandKind::Breakdown,
            Self::Split { .. } => CommandKind::Split,
            Self::Escape { .. } => CommandKind::Escape,
            Self::Extrude { .. } => CommandKind::Extrude,
            Self::Finish { .. } => CommandKind::Finish,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct CommandParseError {
    command: &'static str,
    field: &'static str,
    reason: &'static str,
    usage: &'static str,
}

impl CommandParseError {
    pub(super) fn new(
        command: &'static str,
        field: &'static str,
        reason: &'static str,
        usage: &'static str,
    ) -> Self {
        Self {
            command,
            field,
            reason,
            usage,
        }
    }

    #[cfg(test)]
    pub(super) fn command(&self) -> &'static str {
        self.command
    }

    #[cfg(test)]
    pub(super) fn field(&self) -> &'static str {
        self.field
    }

    #[cfg(test)]
    pub(super) fn reason(&self) -> &'static str {
        self.reason
    }

    #[cfg(test)]
    pub(super) fn usage(&self) -> &'static str {
        self.usage
    }
}

impl std::fmt::Display for CommandParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "入力エラー: {}: {} (コマンド: {}, 使い方: {})",
            self.field, self.reason, self.command, self.usage
        )
    }
}

impl std::error::Error for CommandParseError {}

#[derive(Debug)]
pub(super) enum CommandValidationError {
    Parse(CommandParseError),
    Application(ApplicationError),
}

impl From<ApplicationError> for CommandValidationError {
    fn from(error: ApplicationError) -> Self {
        Self::Application(error)
    }
}

pub(super) fn parse_project_category_input(
    value: &str,
) -> Result<Option<ProjectCategory>, CommandParseError> {
    match value.to_lowercase().as_str() {
        "_" | "none" | "clear" => Ok(None),
        _ => read_project_category(value).map(Some).ok_or_else(|| {
            CommandParseError::new("類", "category", "カテゴリが不正です", "類 <カテゴリ>")
        }),
    }
}

pub(super) fn validate_command_input(command: &Command) -> Result<(), CommandValidationError> {
    match command {
        Command::Action(CommandAction::StringValue {
            kind: CommandKind::Rename,
            value,
            ..
        }) => {
            validate_task_name(value, "name")?;
            Ok(())
        }
        Command::Estimate { minutes } => {
            estimated_work_seconds_from_minutes(*minutes)?;
            Ok(())
        }
        Command::Action(CommandAction::StringValue {
            kind: CommandKind::Category,
            value,
            ..
        }) => {
            parse_project_category_input(value).map_err(CommandValidationError::Parse)?;
            Ok(())
        }
        Command::Action(CommandAction::TimeExpression {
            kind: CommandKind::Deadline,
            values,
            ..
        }) => {
            let valid = match values.as_slice() {
                [value] => {
                    value == "消" || is_deadline_date(value) || parse_deadline_time(value).is_some()
                }
                [first, second] => {
                    (is_deadline_date(first) && parse_deadline_time(second).is_some())
                        || (parse_deadline_time(first).is_some() && is_deadline_date(second))
                }
                _ => false,
            };
            if valid {
                Ok(())
            } else {
                Err(CommandValidationError::Parse(CommandParseError::new(
                    "〆",
                    "deadline",
                    "日時が不正です",
                    DEADLINE_USAGE,
                )))
            }
        }
        _ => Ok(()),
    }
}

pub(super) fn is_relative_deadline_date(value: &str) -> bool {
    value.starts_with(['今', '明'])
        || matches!(value, "月" | "火" | "水" | "木" | "金" | "土" | "日")
}

fn is_deadline_date(value: &str) -> bool {
    is_relative_deadline_date(value)
        || Regex::new(r"^\d{1,2}/\d{1,2}$")
            .expect("valid regex")
            .is_match(value)
        || NaiveDate::parse_from_str(value, "%Y/%m/%d").is_ok()
}

pub(super) fn parse_deadline_time(value: &str) -> Option<(NaiveTime, bool)> {
    let (hour, minute) = value.split_once(':')?;
    let parse_component = |component: &str| {
        if (1..=2).contains(&component.len()) && component.bytes().all(|b| b.is_ascii_digit()) {
            component.parse::<u32>().ok()
        } else {
            None
        }
    };
    let hour = parse_component(hour)?;
    let minute = parse_component(minute)?;
    if hour >= 30 {
        return None;
    }
    Some((NaiveTime::from_hms_opt(hour % 24, minute, 0)?, hour >= 24))
}

pub(super) fn parse_interactive_command(input: &str) -> Result<Command, CommandParseError> {
    if input.trim().is_empty() || input.trim_start().starts_with('#') || input.starts_with('0') {
        return Ok(Command::Noop);
    }

    let tokens = tokenize(input).map_err(command_lex_error)?;
    parse_command_tokens(&tokens, ParseMode::Interactive)
}

pub(super) fn parse_interactive_command_with_maintenance_kind(
    input: &str,
) -> (Result<Command, CommandParseError>, Option<CommandKind>) {
    if input.trim().is_empty() || input.trim_start().starts_with('#') || input.starts_with('0') {
        return (Ok(Command::Noop), None);
    }

    let tokenization = tokenize_with_prefix(input);
    let maintenance_kind = maintenance_kind_from_tokens(&tokenization.prefix_tokens);
    let command = tokenization.tokens.map_err(command_lex_error);
    (
        command.and_then(|tokens| parse_command_tokens(&tokens, ParseMode::Interactive)),
        maintenance_kind,
    )
}

fn command_lex_error(error: super::cli_syntax::CliLexError) -> CommandParseError {
    CommandParseError::new(
        "入力",
        "syntax",
        error.kind().reason(),
        "<command> [arguments]",
    )
}

fn maintenance_kind_from_tokens(tokens: &[String]) -> Option<CommandKind> {
    match tokens {
        [name, subcommand, ..] if name == "backup" && subcommand == "verify" => {
            Some(CommandKind::BackupVerify)
        }
        [name, ..] if name == "backup" => Some(CommandKind::Backup),
        [name, subcommand, ..] if name == "restore" && subcommand == "current" => {
            Some(CommandKind::RestoreCurrent)
        }
        [name, ..] if name == "restore" => Some(CommandKind::Restore),
        _ => None,
    }
}

pub(super) fn parse_command_tokens(
    tokens: &[String],
    mode: ParseMode,
) -> Result<Command, CommandParseError> {
    let Some(name) = tokens.first().map(String::as_str) else {
        return Ok(Command::Noop);
    };
    if name.starts_with('#') {
        return Ok(Command::Noop);
    }

    if mode == ParseMode::Interactive {
        let shortcut = match tokens {
            [value] if value == "t" => Some(Command::TuckAway),
            [value] if value == "h" => Some(Command::Defer {
                amount: 1,
                unit: "時間".to_string(),
            }),
            [value] if value == "D" => Some(Command::Defer {
                amount: 86_400,
                unit: "秒".to_string(),
            }),
            [value] if value == "d" => Some(Command::InteractiveShortcut(
                InteractiveShortcut::NextMorning,
            )),
            [value] if value == "w" => {
                Some(Command::InteractiveShortcut(InteractiveShortcut::NextWeek))
            }
            [value] if value == "W" => Some(Command::InteractiveShortcut(
                InteractiveShortcut::DeferRoutine,
            )),
            [value] if value == "y" => {
                Some(Command::InteractiveShortcut(InteractiveShortcut::FiveYears))
            }
            _ => None,
        };
        if let Some(shortcut) = shortcut {
            return Ok(shortcut);
        }
    }

    let arguments = &tokens[1..];

    if name == "backup" && arguments.first().is_some_and(|value| value == "verify") {
        let definition = CommandDefinition::new(
            CommandKind::BackupVerify,
            "backup verify",
            "backup verify <snapshot_dir>",
            2,
            Some(2),
        );
        definition.validate_argument_count(arguments)?;
        return Ok(Command::BackupVerify {
            snapshot_directory: PathBuf::from(&arguments[1]),
        });
    }

    if name == "restore" && arguments.first().is_some_and(|value| value == "current") {
        let definition = CommandDefinition::new(
            CommandKind::RestoreCurrent,
            "restore current",
            "restore current <snapshot_dir> <pre_backup_dir> REPLACE_CURRENT_STORAGE",
            4,
            Some(4),
        );
        definition.validate_argument_count(arguments)?;
        if arguments[3] != "REPLACE_CURRENT_STORAGE" {
            return Err(parse_error(
                definition.canonical_name,
                "confirmation",
                "確認tokenが正しくありません",
                definition.usage,
            ));
        }
        return Ok(Command::RestoreCurrent {
            snapshot_directory: PathBuf::from(&arguments[1]),
            pre_backup_directory: PathBuf::from(&arguments[2]),
        });
    }

    let Some(definition) = command_definition(name) else {
        return Ok(Command::ShowAll {
            pattern: Some(name.to_string()),
        });
    };

    if matches!(
        definition.kind,
        CommandKind::FocusHighest | CommandKind::FocusLowest
    ) && mode == ParseMode::NonInteractive
    {
        return Ok(Command::ShowAll {
            pattern: Some(name.to_string()),
        });
    }

    definition.validate_argument_count(arguments)?;

    match definition.kind {
        CommandKind::TuckAway => parse_tuck_away(definition, mode),
        CommandKind::Estimate => parse_estimate(definition, arguments),
        CommandKind::Focus => parse_focus(definition, arguments),
        CommandKind::Arrange => parse_arrange(definition, arguments),
        CommandKind::ShowAll => Ok(Command::ShowAll {
            pattern: arguments.first().cloned(),
        }),
        CommandKind::Completed => Ok(Command::Completed {
            date: arguments.first().cloned(),
        }),
        CommandKind::Backup => Ok(Command::Backup {
            snapshot_directory: PathBuf::from(&arguments[0]),
        }),
        CommandKind::Restore => Ok(Command::Restore {
            snapshot_directory: PathBuf::from(&arguments[0]),
            destination_directory: PathBuf::from(&arguments[1]),
        }),
        CommandKind::Defer => parse_defer(definition, arguments),
        _ => parse_action(definition, arguments),
    }
}

fn parse_defer(
    definition: CommandDefinition,
    arguments: &[String],
) -> Result<Command, CommandParseError> {
    let (amount, unit) = match arguments {
        [amount, unit] => (amount.as_str(), unit.to_lowercase()),
        [value] => {
            if let Some(date) = parse_defer_date(value) {
                return Ok(Command::DeferOnDate(date));
            }
            let unsigned = value.strip_prefix(['+', '-']).unwrap_or(value);
            let (digits, suffix) = split_amount_and_unit(unsigned);
            let unit = suffix.to_lowercase();
            if digits.is_empty() || !is_defer_day_unit(&unit) {
                return parse_action(definition, arguments);
            }
            (&value[..value.len() - suffix.len()], unit)
        }
        _ => unreachable!("defer argument count was validated"),
    };
    Ok(Command::Defer {
        amount: parse_i64(amount, definition, "amount", "整数で指定してください")?,
        unit,
    })
}

fn parse_defer_date(value: &str) -> Option<DeferDate> {
    if value == "明" {
        return Some(DeferDate::Tomorrow);
    }
    if let Some(weekday) = parse_japanese_weekday(value) {
        return Some(DeferDate::Weekday(weekday));
    }
    if is_year_month_day(value) {
        return NaiveDate::parse_from_str(value, "%Y/%m/%d")
            .ok()
            .map(DeferDate::CalendarDate);
    }
    parse_month_day(value).map(|_| DeferDate::MonthDay(value.to_owned()))
}

pub(super) fn parse_japanese_weekday(value: &str) -> Option<Weekday> {
    match value {
        "月" => Some(Weekday::Mon),
        "火" => Some(Weekday::Tue),
        "水" => Some(Weekday::Wed),
        "木" => Some(Weekday::Thu),
        "金" => Some(Weekday::Fri),
        "土" => Some(Weekday::Sat),
        "日" => Some(Weekday::Sun),
        _ => None,
    }
}

pub(super) fn parse_month_day(value: &str) -> Option<(u32, u32)> {
    let regex = Regex::new(r"^(\d{1,2})/(\d{1,2})$").unwrap();
    let captures = regex.captures(value)?;
    Some((captures[1].parse().ok()?, captures[2].parse().ok()?))
}

pub(super) fn is_year_month_day(value: &str) -> bool {
    Regex::new(r"^\d{4}/\d{2}/\d{2}$").unwrap().is_match(value)
}

pub(super) fn parse_non_interactive_command_tokens(
    tokens: &[String],
) -> Result<Command, CommandParseError> {
    if tokens.first().is_some_and(|name| name.starts_with('0')) {
        return Ok(Command::Noop);
    }
    parse_command_tokens(tokens, ParseMode::NonInteractive)
}

fn parse_tuck_away(
    definition: CommandDefinition,
    mode: ParseMode,
) -> Result<Command, CommandParseError> {
    if mode == ParseMode::NonInteractive {
        return Err(parse_error(
            definition.canonical_name,
            "mode",
            "対話モード専用です",
            definition.usage,
        ));
    }
    Ok(Command::TuckAway)
}

fn parse_estimate(
    definition: CommandDefinition,
    arguments: &[String],
) -> Result<Command, CommandParseError> {
    let value = required_argument(arguments, definition, "estimated_work_minutes")?;
    Ok(Command::Estimate {
        minutes: parse_i64(
            value,
            definition,
            "estimated_work_minutes",
            "整数で指定してください",
        )?,
    })
}

fn parse_focus(
    definition: CommandDefinition,
    arguments: &[String],
) -> Result<Command, CommandParseError> {
    let value = required_argument(arguments, definition, "task_id")?;
    Ok(Command::Focus {
        task_id: Uuid::parse_str(value).map_err(|_| {
            parse_error(
                definition.canonical_name,
                "task_id",
                "UUIDで指定してください",
                definition.usage,
            )
        })?,
    })
}

fn parse_arrange(
    definition: CommandDefinition,
    arguments: &[String],
) -> Result<Command, CommandParseError> {
    let minutes = arguments
        .first()
        .map(|value| {
            parse_i64(
                value,
                definition,
                "estimated_work_minutes",
                "整数で指定してください",
            )
        })
        .transpose()?;
    let includes_zero_estimate = match arguments.get(1).map(String::as_str) {
        None => false,
        Some("全" | "all") => true,
        Some(_) => {
            return Err(parse_error(
                definition.canonical_name,
                "includes_zero_estimate",
                "全またはallで指定してください",
                definition.usage,
            ));
        }
    };
    Ok(Command::Arrange {
        minutes,
        includes_zero_estimate,
    })
}

fn parse_pack_date(raw: &str) -> Option<PackDate> {
    if let Some((month, day)) = parse_month_day(raw) {
        NaiveDate::from_ymd_opt(2000, month, day)?;
        return Some(PackDate::MonthDay(month, day));
    }
    let format = if Regex::new(r"^[0-9]{4}/[0-9]{1,2}/[0-9]{1,2}$")
        .unwrap()
        .is_match(raw)
    {
        "%Y/%m/%d"
    } else if Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$")
        .unwrap()
        .is_match(raw)
    {
        "%Y-%m-%d"
    } else {
        return None;
    };
    NaiveDate::parse_from_str(raw, format)
        .ok()
        .map(PackDate::Date)
}

fn parse_action(
    definition: CommandDefinition,
    arguments: &[String],
) -> Result<Command, CommandParseError> {
    let kind = definition.kind;
    let canonical_name = definition.canonical_name;
    let action = match kind {
        CommandKind::NewProject | CommandKind::HobbyProject | CommandKind::UnplannedProject => {
            let name = required_argument(arguments, definition, "task_name")?;
            CommandAction::NewProject {
                kind,
                canonical_name,
                name: name.to_string(),
                estimated_minutes: optional_i64(
                    arguments.get(1),
                    definition,
                    "estimated_work_minutes",
                )?,
            }
        }
        CommandKind::Sequential => {
            let [name, estimated_minutes, begin_index, end_index, suffix @ ..] = arguments else {
                unreachable!("sequential arity was validated before field parsing")
            };
            CommandAction::Sequential {
                name: name.clone(),
                estimated_minutes: parse_integer_field(
                    estimated_minutes,
                    definition,
                    "estimated_work_minutes",
                )?,
                begin_index: parse_integer_field(begin_index, definition, "begin_index")?,
                end_index: parse_integer_field(end_index, definition, "end_index")?,
                suffix: suffix.first().cloned(),
            }
        }
        CommandKind::Repeat => {
            let [name, estimated_minutes, interval_days, times @ ..] = arguments else {
                unreachable!("repeat arity was validated before field parsing")
            };
            CommandAction::Repeat {
                name: name.clone(),
                estimated_minutes: parse_integer_field(
                    estimated_minutes,
                    definition,
                    "estimated_work_minutes",
                )?,
                interval_days: parse_integer_field(
                    interval_days,
                    definition,
                    "repetition_interval_days",
                )?,
                start_time: parse_repeat_time(times.first(), definition, "repetition_start_time")?,
                deadline_time: parse_repeat_time(
                    times.get(1),
                    definition,
                    "repetition_deadline_time",
                )?,
            }
        }
        CommandKind::Appointment | CommandKind::Start | CommandKind::Defer => {
            CommandAction::TimeExpression {
                kind,
                canonical_name,
                values: arguments.to_vec(),
            }
        }
        CommandKind::Tail => CommandAction::OptionalPattern {
            kind,
            canonical_name,
            pattern: arguments.first().cloned(),
        },
        CommandKind::Pick => CommandAction::Pick {
            task_id: arguments
                .first()
                .map(|value| {
                    Uuid::parse_str(value).map_err(|_| {
                        parse_error(
                            canonical_name,
                            "task_id",
                            "UUIDで指定してください",
                            definition.usage,
                        )
                    })
                })
                .transpose()?,
        },
        CommandKind::NextUp => {
            let name = required_argument(arguments, definition, "task_name")?;
            CommandAction::TaskWithEstimate {
                kind,
                canonical_name,
                name: name.to_string(),
                estimated_minutes: optional_i64(
                    arguments.get(1),
                    definition,
                    "estimated_work_minutes",
                )?,
            }
        }
        CommandKind::Breakdown => CommandAction::TaskNames {
            names: arguments.to_vec(),
        },
        CommandKind::Split => {
            let [minutes, name] = arguments else {
                unreachable!("split arity was validated before field parsing")
            };
            CommandAction::Split {
                minutes: parse_integer_field(minutes, definition, "minutes")?,
                name: name.clone(),
            }
        }
        CommandKind::Deadline => CommandAction::TimeExpression {
            kind,
            canonical_name,
            values: arguments.to_vec(),
        },
        CommandKind::Rename => CommandAction::StringValue {
            kind,
            canonical_name,
            value: required_argument(arguments, definition, "name")?.to_string(),
        },
        CommandKind::Category => CommandAction::StringValue {
            kind,
            canonical_name,
            value: required_argument(arguments, definition, "category")?.to_string(),
        },
        CommandKind::Actual | CommandKind::Priority => CommandAction::IntegerValue {
            kind,
            canonical_name,
            value: parse_integer_field(
                required_argument(arguments, definition, "value")?,
                definition,
                "value",
            )?,
        },
        CommandKind::Work | CommandKind::WorkSlice => CommandAction::OptionalInteger {
            kind,
            canonical_name,
            value: optional_i64(arguments.first(), definition, "actual_work_minutes")?,
        },
        CommandKind::Escape => CommandAction::Escape {
            defer_expression: (!arguments.is_empty()).then(|| arguments.to_vec()),
        },
        CommandKind::Extrude => CommandAction::Extrude {
            step_days: arguments
                .first()
                .map(|value| {
                    value.parse::<u16>().map_err(|_| {
                        parse_error(
                            definition.canonical_name,
                            "step_days",
                            "0以上65535以下の整数で指定してください",
                            definition.usage,
                        )
                    })
                })
                .transpose()?,
        },
        CommandKind::Clear | CommandKind::Gather => CommandAction::ClearOrGather {
            kind,
            canonical_name,
            values: arguments.to_vec(),
        },
        CommandKind::Finish => CommandAction::Finish {
            values: arguments.to_vec(),
        },
        CommandKind::FocusHighest => CommandAction::FocusMode {
            kind,
            canonical_name,
            recent_days: None,
        },
        CommandKind::FocusLowest => {
            let recent_days = arguments
                .first()
                .map(|value| {
                    if !value.chars().all(|character| character.is_ascii_digit()) {
                        return Err(parse_error(
                            canonical_name,
                            "recent_days",
                            "0以上の整数で指定してください",
                            definition.usage,
                        ));
                    }
                    parse_i64(
                        value,
                        definition,
                        "recent_days",
                        "0以上の整数で指定してください",
                    )
                })
                .transpose()?;
            CommandAction::FocusMode {
                kind,
                canonical_name,
                recent_days,
            }
        }
        CommandKind::Timer => match arguments.first().map(String::as_str) {
            None => CommandAction::NoArguments {
                kind,
                canonical_name,
            },
            Some("忘" | "forget") => CommandAction::TimerForget,
            Some(_) => {
                return Err(parse_error(
                    canonical_name,
                    "arguments",
                    "忘またはforgetで指定してください",
                    definition.usage,
                ));
            }
        },
        CommandKind::Pack => {
            let preview = arguments
                .last()
                .is_some_and(|v| matches!(v.as_str(), "試算" | "preview"));
            let dates = &arguments[..arguments.len() - usize::from(preview)];
            let last = match dates {
                [] => None,
                [raw] => Some(parse_pack_date(raw).ok_or_else(|| {
                    parse_error(
                        canonical_name,
                        "最終日",
                        "M/D、YYYY/M/DまたはYYYY-MM-DDで指定してください",
                        PACK_USAGE,
                    )
                })?),
                _ => {
                    return Err(parse_error(
                        canonical_name,
                        "arguments",
                        "最終日と試算をこの順で指定してください",
                        definition.usage,
                    ))
                }
            };
            CommandAction::Pack { last, preview }
        }
        CommandKind::Tree
        | CommandKind::Ancestor
        | CommandKind::Root
        | CommandKind::Leaves
        | CommandKind::Today
        | CommandKind::NonRepetitive
        | CommandKind::Calendar
        | CommandKind::Band
        | CommandKind::RoutineLoad
        | CommandKind::Open
        | CommandKind::Obsidian
        | CommandKind::Unfocus
        | CommandKind::Parent
        | CommandKind::Children
        | CommandKind::Deepest
        | CommandKind::Wait
        | CommandKind::DeferRoutines
        | CommandKind::Flatten
        | CommandKind::Verify => CommandAction::NoArguments {
            kind,
            canonical_name,
        },
        CommandKind::Noop
        | CommandKind::ShowAll
        | CommandKind::Completed
        | CommandKind::Focus
        | CommandKind::Estimate
        | CommandKind::Arrange
        | CommandKind::TuckAway
        | CommandKind::Backup
        | CommandKind::BackupVerify
        | CommandKind::Restore
        | CommandKind::RestoreCurrent => unreachable!("handled before action parsing"),
    };
    Ok(Command::Action(action))
}

fn required_argument<'a>(
    arguments: &'a [String],
    definition: CommandDefinition,
    field: &'static str,
) -> Result<&'a str, CommandParseError> {
    arguments.first().map(String::as_str).ok_or_else(|| {
        parse_error(
            definition.canonical_name,
            field,
            "値が必要です",
            definition.usage,
        )
    })
}

fn optional_i64(
    value: Option<&String>,
    definition: CommandDefinition,
    field: &'static str,
) -> Result<Option<i64>, CommandParseError> {
    value
        .map(|value| parse_integer_field(value, definition, field))
        .transpose()
}

fn parse_repeat_time(
    value: Option<&String>,
    definition: CommandDefinition,
    field: &'static str,
) -> Result<Option<NaiveTime>, CommandParseError> {
    value
        .map(|value| {
            let padded;
            let value = if matches!(value.as_bytes(), [b'0'..=b'9', b':', ..]) {
                padded = format!("0{value}");
                &padded
            } else {
                value
            };
            let format = match value.len() {
                5 => "%H:%M",
                8 => "%H:%M:%S",
                _ => "",
            };
            NaiveTime::parse_from_str(value, format)
                .ok()
                .filter(|time| {
                    time.format(format).to_string() == *value
                        && chrono::Timelike::nanosecond(time) == 0
                })
                .ok_or_else(|| {
                    parse_error(
                        definition.canonical_name,
                        field,
                        "1:00 または 01:00:30 のように指定してください",
                        definition.usage,
                    )
                })
        })
        .transpose()
}

fn parse_integer_field(
    value: &str,
    definition: CommandDefinition,
    field: &'static str,
) -> Result<i64, CommandParseError> {
    parse_i64(value, definition, field, "整数で指定してください")
}

fn parse_i64(
    value: &str,
    definition: CommandDefinition,
    field: &'static str,
    reason: &'static str,
) -> Result<i64, CommandParseError> {
    value
        .parse()
        .map_err(|_| parse_error(definition.canonical_name, field, reason, definition.usage))
}

fn parse_error(
    command: &'static str,
    field: &'static str,
    reason: &'static str,
    usage: &'static str,
) -> CommandParseError {
    CommandParseError {
        command,
        field,
        reason,
        usage,
    }
}

fn command_definition(name: &str) -> Option<CommandDefinition> {
    use CommandKind as Kind;

    let definition = match name {
        "伏" | "tuck" | "t" => CommandDefinition::new(Kind::TuckAway, "tuck", "tuck", 0, Some(0)),
        "新" | "new" => {
            CommandDefinition::new(Kind::NewProject, "新", "新 <name> [minutes]", 1, Some(2))
        }
        "遊" | "hobby" => {
            CommandDefinition::new(Kind::HobbyProject, "遊", "遊 <name> [minutes]", 1, Some(2))
        }
        "突" | "unplanned" => CommandDefinition::new(
            Kind::UnplannedProject,
            "突",
            "突 <name> [minutes]",
            1,
            Some(2),
        ),
        "連" | "sequential" | "seq" => CommandDefinition::new(
            Kind::Sequential,
            "連",
            "連 <name> <minutes> <begin> <end> [suffix]",
            4,
            Some(5),
        ),
        "繰" | "repeat" => CommandDefinition::new(
            Kind::Repeat,
            "繰",
            "繰 <名前> <見積分> <繰返間隔> [開始時刻] [締切時刻]",
            3,
            Some(5),
        ),
        "約" | "appointment" => {
            CommandDefinition::new(Kind::Appointment, "約", "約 <日付> [時刻]", 1, Some(2))
        }
        "始" | "start" => {
            CommandDefinition::new(Kind::Start, "始", "始 <日付> [時刻]", 1, Some(2))
        }
        "樹" | "tree" => CommandDefinition::new(Kind::Tree, "樹", "樹", 0, Some(0)),
        "条" | "祖" | "ancestor" | "anc" => {
            CommandDefinition::new(Kind::Ancestor, "条", "条", 0, Some(0))
        }
        "根" | "root" => CommandDefinition::new(Kind::Root, "根", "根", 0, Some(0)),
        "葉" | "leaves" | "leaf" | "lf" => {
            CommandDefinition::new(Kind::Leaves, "葉", "葉", 0, Some(0))
        }
        "全" | "all" => CommandDefinition::new(Kind::ShowAll, "全", "全 [pattern]", 0, Some(1)),
        "済" | "completed" => {
            CommandDefinition::new(Kind::Completed, "済", "済 [日付]", 0, Some(1))
        }
        "尾" => CommandDefinition::new(Kind::Tail, "尾", "尾 [pattern]", 0, Some(1)),
        "今" | "today" => CommandDefinition::new(Kind::Today, "今", "今", 0, Some(0)),
        "単" | "non_repetitive" => {
            CommandDefinition::new(Kind::NonRepetitive, "単", "単", 0, Some(0))
        }
        "暦" | "cal" => CommandDefinition::new(Kind::Calendar, "暦", "暦", 0, Some(0)),
        "帯" | "band" => CommandDefinition::new(Kind::Band, "帯", "帯", 0, Some(0)),
        "荷" | "routine-load" => CommandDefinition::new(Kind::RoutineLoad, "荷", "荷", 0, Some(0)),
        "見" | "focus" | "fc" => {
            CommandDefinition::new(Kind::Focus, "見", "見 <task_id>", 1, None)
        }
        "選" | "pick" => CommandDefinition::new(Kind::Pick, "選", "選 [task_id]", 0, None),
        "開" | "open" | "op" => CommandDefinition::new(Kind::Open, "開", "開", 0, Some(0)),
        "計" | "timer" => CommandDefinition::new(Kind::Timer, "計", "計 [忘]", 0, Some(1)),
        "黒" | "obs" => CommandDefinition::new(Kind::Obsidian, "黒", "黒", 0, Some(0)),
        "外" | "unfocus" | "ufc" => CommandDefinition::new(Kind::Unfocus, "外", "外", 0, Some(0)),
        "親" | "parent" => CommandDefinition::new(Kind::Parent, "親", "親", 0, Some(0)),
        "子" | "children" | "ch" => CommandDefinition::new(Kind::Children, "子", "子", 0, Some(0)),
        "深" | "deep" | "deepest" => CommandDefinition::new(Kind::Deepest, "深", "深", 0, Some(0)),
        "上" | "nextup" | "nu" => {
            CommandDefinition::new(Kind::NextUp, "上", "上 <name> [minutes]", 1, Some(2))
        }
        "下" | "breakdown" | "bd" => {
            CommandDefinition::new(Kind::Breakdown, "下", "下 <name>...", 1, None)
        }
        "割" | "split" | "sp" => {
            CommandDefinition::new(Kind::Split, "割", "割 <minutes> <name>", 2, Some(2))
        }
        "待" | "wait" => CommandDefinition::new(Kind::Wait, "待", "待", 0, Some(0)),
        "〆" | "締" | "deadline" => {
            CommandDefinition::new(Kind::Deadline, "〆", DEADLINE_USAGE, 1, Some(2))
        }
        "予" | "estimate" | "es" => {
            CommandDefinition::new(Kind::Estimate, "予", "予 <分>", 1, Some(1))
        }
        "揃" | "arrange" | "arr" => {
            CommandDefinition::new(Kind::Arrange, "揃", "揃 [<分> [全]]", 0, Some(2))
        }
        "実" | "actual" | "ac" => {
            CommandDefinition::new(Kind::Actual, "実", "実 <integer>", 1, Some(1))
        }
        "重" | "priority" | "pr" => {
            CommandDefinition::new(Kind::Priority, "重", "重 <integer>", 1, Some(1))
        }
        "名" => CommandDefinition::new(Kind::Rename, "名", "名 <name>", 1, Some(1)),
        "類" | "category" | "cat" => {
            CommandDefinition::new(Kind::Category, "類", "類 <カテゴリ>", 1, Some(1))
        }
        "働" | "work" | "wk" => {
            CommandDefinition::new(Kind::Work, "働", "働 [minutes]", 0, Some(1))
        }
        "刻" | "slice" => {
            CommandDefinition::new(Kind::WorkSlice, "刻", "刻 [minutes]", 0, Some(1))
        }
        "後" | "defer" => CommandDefinition::new(Kind::Defer, "後", "後 <量> [単位]", 1, Some(2)),
        "清" | "defer_all_frequent_routines" => {
            CommandDefinition::new(Kind::DeferRoutines, "清", "清", 0, Some(0))
        }
        "逃" | "escape" | "esc" => {
            CommandDefinition::new(Kind::Escape, "逃", "逃 [量] [単位]", 0, Some(2))
        }
        "平" | "flatten" | "flat" => CommandDefinition::new(Kind::Flatten, "平", "平", 0, Some(0)),
        "詰" | "pack" => CommandDefinition::new(Kind::Pack, "詰", PACK_USAGE, 0, Some(2)),
        "押" | "extrude" => CommandDefinition::new(Kind::Extrude, "押", "押 [days]", 0, Some(1)),
        "空" | "clear" => {
            CommandDefinition::new(Kind::Clear, "空", "空 <日付> [時刻]", 1, Some(2))
        }
        "集" | "gather" => {
            CommandDefinition::new(Kind::Gather, "集", "集 <日付> [時刻]", 1, Some(2))
        }
        "終" | "finish" | "fin" => {
            CommandDefinition::new(Kind::Finish, "終", "終 [日付] [時刻]", 0, Some(2))
        }
        "高" | "high" | "hi" | "highest" => {
            CommandDefinition::new(Kind::FocusHighest, "高", "高", 0, Some(0))
        }
        "低" | "low" | "lo" | "lowest" => {
            CommandDefinition::new(Kind::FocusLowest, "低", "低 [days]", 0, Some(1))
        }
        "backup" => {
            CommandDefinition::new(Kind::Backup, "backup", "backup <snapshot_dir>", 1, Some(1))
        }
        "restore" => CommandDefinition::new(
            Kind::Restore,
            "restore",
            "restore <snapshot_dir> <destination_dir>",
            2,
            Some(2),
        ),
        "検証" => CommandDefinition::new(Kind::Verify, "検証", "検証", 0, Some(0)),
        _ => return None,
    };
    Some(definition)
}

#[cfg(test)]
pub(super) fn command_with_minimum_valid_arguments(command: &str) -> String {
    let arguments = match command {
        "新" | "new" | "遊" | "hobby" | "突" | "unplanned" => " project 15",
        "連" | "sequential" | "seq" => " task 15 1 2",
        "繰" | "repeat" => " task 15 2",
        "約" | "appointment" | "始" | "start" => " 今",
        "見" | "focus" | "fc" | "選" | "pick" => " 00000000-0000-0000-0000-000000000001",
        "上" | "nextup" | "nu" | "下" | "breakdown" | "bd" => " task 15",
        "割" | "split" | "sp" => " 15 child",
        "〆" | "締" | "deadline" => " 今",
        "予" | "estimate" | "es" | "揃" | "arrange" | "arr" | "実" | "actual" | "ac" | "重"
        | "priority" | "pr" | "働" | "work" | "wk" | "刻" | "slice" | "押" | "extrude" => " 15",
        "類" | "category" | "cat" => " 資",
        "名" => " task",
        "後" | "defer" | "逃" | "escape" | "esc" => " 1 秒",
        "空" | "clear" | "集" | "gather" => " 明",
        "終" | "finish" | "fin" => " 今",
        "backup" => " snapshot",
        _ => "",
    };
    format!("{command}{arguments}")
}

#[cfg(test)]
pub(super) fn representative_valid_commands() -> Vec<Command> {
    let names = [
        "新", "遊", "突", "連", "繰", "約", "始", "樹", "条", "根", "葉", "全", "済", "尾", "今",
        "単", "暦", "帯", "荷", "見", "選", "開", "計", "黒", "外", "親", "子", "深", "上", "下",
        "割", "待", "〆", "予", "揃", "実", "重", "名", "類", "働", "刻", "後", "清", "逃", "平",
        "詰", "押", "空", "集", "終", "高", "低", "backup", "検証",
    ];
    let mut commands = vec![Command::Noop];
    commands.extend(names.into_iter().map(|name| {
        let mode = if matches!(name, "高" | "低") {
            ParseMode::Interactive
        } else {
            ParseMode::NonInteractive
        };
        let input = command_with_minimum_valid_arguments(name);
        match mode {
            ParseMode::Interactive => parse_interactive_command(&input),
            ParseMode::NonInteractive => {
                let tokens = tokenize(&input).expect("representative command must tokenize");
                parse_non_interactive_command_tokens(&tokens)
            }
        }
        .expect("representative command must parse")
    }));
    commands.extend(["t", "d", "w", "W", "y"].map(|shortcut| {
        parse_interactive_command(shortcut).expect("representative interactive shortcut must parse")
    }));
    commands.extend(
        [
            vec!["backup", "verify", "snapshot"],
            vec!["restore", "snapshot", "destination"],
            vec![
                "restore",
                "current",
                "snapshot",
                "pre-backup",
                "REPLACE_CURRENT_STORAGE",
            ],
        ]
        .map(|tokens| {
            parse_non_interactive_command_tokens(
                &tokens.into_iter().map(str::to_string).collect::<Vec<_>>(),
            )
            .expect("representative maintenance command must parse")
        }),
    );
    commands
}
