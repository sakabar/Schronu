use crate::{
    application::completed_task_report::CompletedTaskReport,
    application::routine_load::RoutineLoadReport,
    application::session_progress::calculate_session_progress,
    entity::task::{ProjectCategory, TaskAttr, TaskTreeError},
};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Weekday};
use std::io::{IsTerminal, Stdout, Write};
use std::path::PathBuf;
use termion::color;
use termion::raw::RawTerminal;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

pub(super) const MAX_COL: u16 = 999;
const TASK_LIST_DATE_BOUNDARY_WIDTH: usize = 88;
const TASK_LIST_DAY_GAP_WIDTH: usize = 157;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SnapshotDisplay {
    pub(super) operation: &'static str,
    pub(super) path: PathBuf,
    pub(super) revision: Option<Uuid>,
    pub(super) file_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SpreadsheetTaskRow<'a> {
    pub(super) ind: &'a str,
    pub(super) task_id: &'a str,
    pub(super) icon: &'a str,
    pub(super) deadline: &'a str,
    pub(super) estimated_datetime: &'a str,
    pub(super) rank: &'a str,
    pub(super) estimated_minutes: &'a str,
    pub(super) priority: &'a str,
    pub(super) category: &'a str,
    pub(super) task_name: &'a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct CompletedTaskReportDisplay {
    pub(super) report: CompletedTaskReport,
}

#[cfg(test)]
impl CompletedTaskReportDisplay {
    pub(super) fn empty() -> Self {
        Self {
            report: CompletedTaskReport {
                rows: Vec::new(),
                in_progress_actual_work_seconds: None,
                total_actual_work_seconds: 0,
                available_seconds: 0,
                recorded_percentage: None,
            },
        }
    }
}

pub(super) fn format_spreadsheet_task_row(row: &SpreadsheetTaskRow<'_>) -> String {
    format!(
        "{} {} {} {} {} {} {} {} {} {}",
        row.ind,
        row.task_id,
        row.icon,
        row.deadline,
        row.estimated_datetime,
        row.rank,
        row.estimated_minutes,
        row.priority,
        row.category,
        row.task_name,
    )
}

pub(super) trait SchronuWriter: Write {
    fn writeln_newline(&mut self, message: &str) -> Result<(), std::io::Error>;

    fn supports_ansi_color(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MessageLevel {
    Plain,
    #[allow(dead_code)] // Retained by the semantic message-level contract.
    Info,
    #[allow(dead_code)] // Retained by the semantic message-level contract.
    Warn,
    #[allow(dead_code)] // Retained by the semantic message-level contract.
    Critical,
    Error,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct DebugTreeRow {
    pub(super) debug: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct AncestorTreeRow {
    pub(super) level: usize,
    pub(super) task_id: Uuid,
    pub(super) first_available_date: NaiveDate,
    pub(super) estimated_minutes: i64,
    pub(super) name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct LeafTreeRow {
    pub(super) remaining_count: usize,
    pub(super) project_name: String,
    pub(super) task_debug: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum TreeDisplay {
    Debug { rows: Vec<DebugTreeRow> },
    Ancestors { rows: Vec<AncestorTreeRow> },
    Leaves { rows: Vec<LeafTreeRow> },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TaskListTaskRow {
    pub(super) ind: usize,
    pub(super) task_id: Uuid,
    pub(super) icon: String,
    pub(super) deadline: String,
    pub(super) scheduled_start: DateTime<Local>,
    pub(super) scheduled_end: DateTime<Local>,
    pub(super) rank: usize,
    pub(super) estimated_minutes: i64,
    pub(super) priority: i64,
    pub(super) project_category: Option<ProjectCategory>,
    pub(super) task_name: String,
    pub(super) kind: TaskListTaskKind,
    pub(super) has_deadline: bool,
    pub(super) give_up_candidate: bool,
}

pub(super) type ProjectedTaskListRow = TaskListTaskRow;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TaskListTaskKind {
    Fixed,
    Repetitive,
    NonRepetitive,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TaskListIconMode {
    Original,
    ApplyGiveUpCandidate,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TaskListColumns {
    ind: String,
    task_id: String,
    icon: String,
    deadline: String,
    estimated_datetime: String,
    rank: String,
    estimated_minutes: String,
    priority: String,
    category: String,
    task_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum TaskListRow {
    Task(TaskListTaskRow),
    Projected(ProjectedTaskListRow),
    Gap { minutes: i64 },
    DayGap { days: i64 },
    DateBoundary,
    Message { text: String },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct TaskCategoryWorkSeconds {
    pub(super) project_category: Option<ProjectCategory>,
    pub(super) seconds: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TaskListDisplay {
    pub(super) rows: Vec<TaskListRow>,
    pub(super) category_work_seconds: Vec<TaskCategoryWorkSeconds>,
    pub(super) category_denominator_seconds: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TaskListMetricsDisplay {
    pub(super) busy_minutes: i64,
    pub(super) lambda_minutes: i64,
    pub(super) estimated_finish_at: DateTime<Local>,
    pub(super) non_repetitive_work_hours: f64,
    pub(super) repetitive_work_hours: f64,
    pub(super) free_hours: f64,
    pub(super) rho: f64,
    pub(super) non_repetitive_rho: f64,
    pub(super) lq: Option<f64>,
    pub(super) non_repetitive_lq: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct CalendarDayRow {
    pub(super) date: NaiveDate,
    pub(super) free_time_minutes: i64,
    pub(super) free_time_diff_minutes: i64,
    pub(super) adjustable_work_seconds: i64,
    pub(super) rho_diff: f64,
    pub(super) rho_goal_diff_hours: f64,
    pub(super) accumulated_rho_goal_diff_minutes: i64,
    pub(super) deadline_diff_seconds: i64,
    pub(super) deadline_ratio: f64,
    pub(super) accumulated_free_diff_minutes: i64,
    pub(super) non_repetitive_free_minutes: i64,
    pub(super) accumulated_rho_diff: f64,
    pub(super) task_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct CalendarSummary {
    pub(super) last_synced_date: NaiveDate,
    pub(super) first_caught_up_date: NaiveDate,
    pub(super) first_leeway_date: NaiveDate,
    pub(super) first_leeway_minutes: i64,
    pub(super) max_accumulated_free_diff_minutes: i64,
    pub(super) max_accumulated_free_diff_date: NaiveDate,
    pub(super) max_accumulated_rho_diff: f64,
    pub(super) max_accumulated_rho_diff_date: NaiveDate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct CalendarAlertIssue {
    pub(super) affected_count: usize,
    pub(super) first_affected_date: NaiveDate,
    pub(super) max_overrun_seconds: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct CalendarAlerts {
    pub(super) today_deadline_issue: Option<CalendarAlertIssue>,
    pub(super) today_capacity_issue: Option<CalendarAlertIssue>,
    pub(super) has_today_new_task_leeway: bool,
    pub(super) tomorrow_deadline_issue: Option<CalendarAlertIssue>,
    pub(super) tomorrow_capacity_issue: Option<CalendarAlertIssue>,
    pub(super) weekly_deadline_issue: Option<CalendarAlertIssue>,
    pub(super) weekly_capacity_issue: Option<CalendarAlertIssue>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct CalendarDisplay {
    pub(super) rows: Vec<CalendarDayRow>,
    pub(super) blank_line_weekday: Weekday,
    pub(super) summary: CalendarSummary,
    pub(super) alerts: CalendarAlerts,
}

pub(super) use crate::application::daily_capacity::DailyBandDurations as BandDurations;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct BandDayRow {
    pub(super) date: NaiveDate,
    pub(super) accumulated_rho_diff_seconds: i64,
    pub(super) accumulated_free_diff_seconds: i64,
    pub(super) durations: BandDurations,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BandDisplay {
    pub(super) rows: Vec<BandDayRow>,
    pub(super) summary: CalendarSummary,
    pub(super) alerts: CalendarAlerts,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PackRow {
    pub(super) parent: Option<(DateTime<Local>, Uuid, String)>,
    pub(super) source_date: NaiveDate,
    pub(super) target_date: NaiveDate,
    pub(super) work_seconds: i64,
    pub(super) priority: i64,
    pub(super) task_id: Uuid,
    pub(super) name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PackDisplay {
    pub(super) rows: Vec<PackRow>,
    pub(super) preview: bool,
    pub(super) first: NaiveDate,
    pub(super) last: NaiveDate,
    pub(super) loads: Vec<(NaiveDate, Option<i64>, Option<i64>)>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct FlattenRow {
    pub(super) source_date: NaiveDate,
    pub(super) target_date: NaiveDate,
    pub(super) work_seconds: i64,
    pub(super) priority: i64,
    pub(super) task_id: Uuid,
    pub(super) name: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FlattenReason {
    FixedStart,
    OnOtherSide,
    CrossesLogicalDate,
    ExceedsDailyCapacity,
    OwnDeadline,
    RelatedDeadline,
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct FlattenReasonSummary {
    pub(super) reason: FlattenReason,
    pub(super) task_count: usize,
    pub(super) representative_task_id: Option<Uuid>,
    pub(super) representative_task_name: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct FlattenUnresolvedDay {
    pub(super) date: NaiveDate,
    pub(super) excess_work_seconds: i64,
    pub(super) reasons: Vec<FlattenReasonSummary>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct FlattenDisplay {
    pub(super) rows: Vec<FlattenRow>,
    pub(super) overflowed_task_count: usize,
    pub(super) overflowed_work_seconds: i64,
    pub(super) had_overload: bool,
    pub(super) unresolved_days: Vec<FlattenUnresolvedDay>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum FocusDisplay {
    Header {
        project_category: Option<ProjectCategory>,
        project_priority: i64,
        task_attr: Result<Box<TaskAttr>, TaskTreeError>,
    },
    Timing {
        estimated_work_seconds: i64,
        actual_work_seconds: i64,
        focus_started_at: DateTime<Local>,
        now: DateTime<Local>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum DisplayModel {
    Message { level: MessageLevel, text: String },
    Snapshot(SnapshotDisplay),
    Tree(TreeDisplay),
    TaskList(TaskListDisplay),
    CompletedTaskReport(CompletedTaskReportDisplay),
    TaskListMetrics(TaskListMetricsDisplay),
    Calendar(CalendarDisplay),
    Band(BandDisplay),
    RoutineLoad(RoutineLoadReport),
    Pack(PackDisplay),
    Flatten(FlattenDisplay),
    Focus(FocusDisplay),
    Sequence(Vec<DisplayModel>),
}

impl Default for DisplayModel {
    fn default() -> Self {
        Self::empty()
    }
}

impl DisplayModel {
    pub(super) fn empty() -> Self {
        Self::Sequence(Vec::new())
    }

    pub(super) fn is_empty(&self) -> bool {
        match self {
            Self::Message { .. } => false,
            Self::Snapshot(_)
            | Self::Tree(_)
            | Self::TaskList(_)
            | Self::CompletedTaskReport(_)
            | Self::TaskListMetrics(_)
            | Self::Calendar(_)
            | Self::RoutineLoad(_)
            | Self::Band(_)
            | Self::Pack(_)
            | Self::Flatten(_)
            | Self::Focus(_) => false,
            Self::Sequence(models) => models.iter().all(Self::is_empty),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RenderMode {
    Flushed,
    Unflushed,
}

pub(super) fn render_display_model_with_mode(
    writer: &mut dyn SchronuWriter,
    model: &DisplayModel,
    mode: RenderMode,
) -> Result<(), std::io::Error> {
    render_display_model(writer, model)?;
    if mode == RenderMode::Flushed {
        writer.flush()?;
    }
    Ok(())
}

pub(super) fn render_display_model(
    writer: &mut dyn SchronuWriter,
    model: &DisplayModel,
) -> Result<(), std::io::Error> {
    match model {
        DisplayModel::Message { level, text } => {
            let prefix = match level {
                MessageLevel::Plain => "",
                MessageLevel::Info => "[Info] ",
                MessageLevel::Warn => "[Warn] ",
                MessageLevel::Critical => "[Crit] ",
                MessageLevel::Error => "[Error] ",
            };
            writer.writeln_newline(&format!("{prefix}{text}"))?;
        }
        DisplayModel::Snapshot(snapshot) => {
            let revision = snapshot
                .revision
                .map(|revision| revision.to_string())
                .unwrap_or_else(|| "none".to_string());
            writer.writeln_newline(&format!(
                "{}: OK {} revision={} files={}",
                snapshot.operation,
                snapshot.path.display(),
                revision,
                snapshot.file_count
            ))?;
        }
        DisplayModel::Tree(tree) => render_tree_display(writer, tree)?,
        DisplayModel::TaskList(task_list) => render_task_list_display(writer, task_list)?,
        DisplayModel::CompletedTaskReport(report) => {
            render_completed_task_report_display(writer, report)?
        }
        DisplayModel::TaskListMetrics(metrics) => {
            render_task_list_metrics_display(writer, metrics)?
        }
        DisplayModel::Calendar(calendar) => render_calendar_display(writer, calendar)?,
        DisplayModel::Band(band) => render_band_display(writer, band)?,
        DisplayModel::RoutineLoad(report) => render_routine_load_report(writer, report)?,
        DisplayModel::Pack(pack) => render_pack_display(writer, pack)?,
        DisplayModel::Flatten(flatten) => render_flatten_display(writer, flatten)?,
        DisplayModel::Focus(focus) => render_focus_display(writer, focus)?,
        DisplayModel::Sequence(models) => {
            for model in models {
                render_display_model(writer, model)?;
            }
        }
    }
    Ok(())
}

fn format_elapsed_seconds(seconds: i64) -> String {
    let seconds = i128::from(seconds);
    let hours = seconds / 3600;
    let minutes = seconds.rem_euclid(3600) / 60;
    let seconds = seconds.rem_euclid(60);
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

fn format_completed_difference(actual: i64, estimated: i64) -> String {
    let difference = i128::from(actual) - i128::from(estimated);
    let sign = if difference < 0 { '-' } else { '+' };
    let magnitude = difference.unsigned_abs();
    let hours = magnitude / 3600;
    let minutes = magnitude % 3600 / 60;
    let seconds = magnitude % 60;
    format!("{sign}{hours:02}:{minutes:02}:{seconds:02}")
}

fn truncate_project_name(project_name: &str) -> String {
    const MAX_WIDTH: usize = 20;
    const CONTENT_WIDTH: usize = MAX_WIDTH - 1;
    if UnicodeWidthStr::width(project_name) <= MAX_WIDTH {
        return project_name.to_string();
    }

    let mut truncated = String::new();
    let mut width = 0;
    for character in project_name.chars() {
        let character_width = unicode_width::UnicodeWidthChar::width(character).unwrap_or(0);
        if width + character_width > CONTENT_WIDTH {
            break;
        }
        truncated.push(character);
        width += character_width;
    }
    truncated.push('…');
    truncated
}

fn render_completed_task_report_display(
    writer: &mut dyn SchronuWriter,
    display: &CompletedTaskReportDisplay,
) -> Result<(), std::io::Error> {
    const HEADERS: [&str; 8] = [
        "完了",
        "実績",
        "見積",
        "差",
        "task_id",
        "プロジェクト",
        "project_id",
        "タスク",
    ];
    let rows = display
        .report
        .rows
        .iter()
        .map(|row| {
            [
                row.completed_at.format("%H:%M").to_string(),
                format_elapsed_seconds(row.actual_work_seconds),
                format_elapsed_seconds(row.estimated_work_seconds),
                format_completed_difference(row.actual_work_seconds, row.estimated_work_seconds),
                row.task_id.to_string(),
                truncate_project_name(&row.project_name),
                row.project_id.to_string(),
                row.task_name.clone(),
            ]
        })
        .collect::<Vec<_>>();
    let mut widths = HEADERS.map(UnicodeWidthStr::width);
    for row in &rows {
        for index in 0..4 {
            widths[index] = widths[index].max(UnicodeWidthStr::width(row[index].as_str()));
        }
        widths[4] = widths[4].max(UnicodeWidthStr::width(row[4].as_str()));
        widths[5] = widths[5]
            .max(UnicodeWidthStr::width(row[5].as_str()))
            .min(20);
        widths[6] = widths[6].max(UnicodeWidthStr::width(row[6].as_str()));
    }

    let format_row = |row: [&str; 8]| {
        let pad_left = |value: &str, width: usize| {
            format!(
                "{}{value}",
                " ".repeat(width - UnicodeWidthStr::width(value))
            )
        };
        let pad_right = |value: &str, width: usize| {
            format!(
                "{value}{}",
                " ".repeat(width - UnicodeWidthStr::width(value))
            )
        };
        format!(
            "{}  {}  {}  {}  {}  {}  {}  {}",
            pad_left(row[0], widths[0]),
            pad_left(row[1], widths[1]),
            pad_left(row[2], widths[2]),
            pad_left(row[3], widths[3]),
            pad_left(row[4], widths[4]),
            pad_right(row[5], widths[5]),
            pad_left(row[6], widths[6]),
            row[7],
        )
    };

    writer.writeln_newline(&format_row(HEADERS))?;
    if rows.is_empty() {
        writer.writeln_newline("完了したタスクはありません。")?;
    } else {
        for row in &rows {
            writer.writeln_newline(&format_row(row.each_ref().map(String::as_str)))?;
        }
    }
    let percentage = display
        .report
        .recorded_percentage
        .map_or_else(|| "--".to_string(), |value| format!("{value}%"));
    let summary = format!(
        "実績合計: {}  利用可能: {}  記録率: {percentage}",
        format_elapsed_seconds(display.report.total_actual_work_seconds),
        format_elapsed_seconds(display.report.available_seconds),
    );
    writer.writeln_newline("")?;
    if let Some(in_progress) = display.report.in_progress_actual_work_seconds {
        writer.writeln_newline(&format!(
            "進行中: {}  {summary}",
            format_elapsed_seconds(in_progress),
        ))
    } else {
        writer.writeln_newline(&summary)
    }
}

fn render_routine_load_report(
    writer: &mut dyn SchronuWriter,
    report: &RoutineLoadReport,
) -> Result<(), std::io::Error> {
    writer.writeln_newline(&format!(
        "今日から{}日後までの繰返負荷 ({}〜{})",
        report.horizon_day_count.saturating_sub(1),
        report.start_date.format("%Y-%m-%d"),
        report.end_date.format("%Y-%m-%d")
    ))?;
    let total_header = format!("{}日合計", report.horizon_day_count);
    let headers = [
        "間隔",
        total_header.as_str(),
        "発生日数",
        "1日平均",
        "プロジェクト / 繰返",
    ];
    let rows = report
        .rows
        .iter()
        .map(|row| {
            [
                format!("{}日", row.repetition_interval_days),
                format_hours_minutes(row.total_work_seconds),
                format!("{}日", row.occurrence_day_count),
                row.display_average_work_seconds()
                    .map(format_hours_minutes)
                    .unwrap_or_else(|| "--:--".to_owned()),
                format!("{} / {}", row.project_name, row.routine_name),
            ]
        })
        .collect::<Vec<_>>();
    let widths = std::array::from_fn(|index| {
        rows.iter()
            .map(|row| UnicodeWidthStr::width(row[index].as_str()))
            .chain(std::iter::once(UnicodeWidthStr::width(headers[index])))
            .max()
            .expect("header width is always present")
    });
    writer.writeln_newline(&format_routine_load_columns(headers, widths))?;
    for row in rows {
        writer.writeln_newline(&format_routine_load_columns(
            row.each_ref().map(String::as_str),
            widths,
        ))?;
    }
    Ok(())
}

fn format_routine_load_columns(cells: [&str; 5], widths: [usize; 4]) -> String {
    let fixed_columns = std::array::from_fn::<_, 4, _>(|index| {
        let value = cells[index];
        format!(
            "{}{}",
            " ".repeat(widths[index].saturating_sub(UnicodeWidthStr::width(value))),
            value
        )
    });
    format!("{}  {}", fixed_columns.join("  "), cells[4])
}

fn format_hours_minutes(seconds: i64) -> String {
    let minutes = seconds.max(0) / 60;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

fn render_task_list_display(
    writer: &mut dyn SchronuWriter,
    display: &TaskListDisplay,
) -> Result<(), std::io::Error> {
    let supports_ansi_color = writer.supports_ansi_color();
    for row in &display.rows {
        writer.writeln_newline(&format_task_list_row_for_display(row, supports_ansi_color))?;
    }
    writer.writeln_newline("")?;
    writer.writeln_newline(&format_task_category_summary(
        &display.category_work_seconds,
        display.category_denominator_seconds,
    ))?;
    writer.writeln_newline("")?;
    Ok(())
}

fn render_task_list_metrics_display(
    writer: &mut dyn SchronuWriter,
    display: &TaskListMetricsDisplay,
) -> Result<(), std::io::Error> {
    let busy_hours = display.busy_minutes as f64 / 60.0;
    writer.writeln_newline(&format!("残り拘束時間は{busy_hours:.1}時間です"))?;

    let lambda_hours = display.lambda_minutes as f64 / 60.0;
    writer.writeln_newline(&format!(
        "完了見込み日時は{:.1}時間後の{}です",
        lambda_hours,
        display.estimated_finish_at.format("%Y/%m/%d %H:%M:%S")
    ))?;

    for (label, repeat, rho, lq) in [
        (
            "rep ρ",
            display.repetitive_work_hours,
            display.rho,
            display.lq,
        ),
        (
            "one ρ",
            0.0,
            display.non_repetitive_rho,
            display.non_repetitive_lq,
        ),
    ] {
        let parts = schronu_shared::rho::format_load_equation(
            display.non_repetitive_work_hours,
            repeat,
            display.free_hours,
            rho,
            lq,
        );
        writer.writeln_newline(&format!("{label} {}", parts.join(" ")))?;
    }
    writer.writeln_newline("")?;
    Ok(())
}

fn render_calendar_display(
    writer: &mut dyn SchronuWriter,
    display: &CalendarDisplay,
) -> Result<(), std::io::Error> {
    for (index, row) in display.rows.iter().rev().enumerate() {
        writer.writeln_newline(&format_calendar_day_row(row))?;
        if row.date.weekday() == display.blank_line_weekday && index + 1 < display.rows.len() {
            writer.writeln_newline("")?;
        }
    }
    writer.writeln_newline(
        "日          \t空          \t空差      \t空差比\t余差    \t余差累    \t〆差      \t〆差比\t空差累    \t単発余暇\t空差累比\tタスク数",
    )?;
    writer.writeln_newline("")?;
    render_calendar_summary(writer, &display.summary)?;
    render_calendar_alerts(writer, display.alerts)?;
    Ok(())
}

const BAND_SECONDS_PER_SEGMENT: i64 = 15 * 60;
pub(super) const BAND_SEGMENTS: usize = 24 * 4;
pub(super) const BAND_SECONDS_PER_DAY: i64 =
    crate::application::daily_capacity::BAND_SECONDS_PER_DAY;
const BAND_UNAVAILABLE_COLOR: u8 = 110;
const TASK_LIST_FIXED_COLOR: u8 = 127;
const REPETITIVE_COLOR: u8 = 33;
const NON_REPETITIVE_COLOR: u8 = 208;
const BAND_FREE_COLOR: u8 = 34;
const DEADLINE_OVERRUN_COLOR: u8 = 196;
const DEADLINE_TODAY_COLOR: u8 = 214;
const FUTURE_DEADLINE_COLOR: u8 = 34;
const GIVE_UP_CANDIDATE_COLOR: u8 = 129;

fn render_band_display(
    writer: &mut dyn SchronuWriter,
    display: &BandDisplay,
) -> Result<(), std::io::Error> {
    let supports_ansi_color = writer.supports_ansi_color();
    writer.writeln_newline(&format_band_legend(supports_ansi_color))?;
    writer.writeln_newline("")?;
    for (index, row) in display.rows.iter().rev().enumerate() {
        writer.writeln_newline(&format_band_day_row(row, supports_ansi_color))?;
        if row.date.weekday() == Weekday::Mon && index + 1 < display.rows.len() {
            writer.writeln_newline("")?;
        }
    }
    writer.writeln_newline("")?;
    render_calendar_summary(writer, &display.summary)?;
    render_calendar_alerts(writer, display.alerts)?;
    Ok(())
}

fn round_band_segment_count(seconds: i64) -> usize {
    let non_negative_seconds = seconds.max(0);
    ((non_negative_seconds.saturating_add(BAND_SECONDS_PER_SEGMENT / 2)) / BAND_SECONDS_PER_SEGMENT)
        as usize
}

fn format_band_segment(symbol: char, count: usize, supports_ansi_color: bool) -> String {
    if count == 0 {
        return String::new();
    }
    if !supports_ansi_color {
        return symbol.to_string().repeat(count);
    }
    let color_value = match symbol {
        '#' => BAND_UNAVAILABLE_COLOR,
        'x' => 244,
        '=' => REPETITIVE_COLOR,
        '-' => NON_REPETITIVE_COLOR,
        ':' => 28,
        '.' => BAND_FREE_COLOR,
        '>' => DEADLINE_OVERRUN_COLOR,
        _ => return symbol.to_string().repeat(count),
    };
    ansi_foreground(
        &symbol.to_string().repeat(count),
        color_value,
        supports_ansi_color,
    )
}

fn ansi_foreground(value: &str, color_value: u8, supports_ansi_color: bool) -> String {
    if !supports_ansi_color {
        return value.to_string();
    }
    format!(
        "{}{}{}",
        color::Fg(color::AnsiValue(color_value)),
        value,
        color::Fg(color::Reset)
    )
}

fn format_band_legend(supports_ansi_color: bool) -> String {
    format!(
        "凡例: {} 利用不可  {} 経過済み  {} 繰返  {} 単発  {} 余差  {} 空き  {} 超過  (1文字=15分)",
        format_band_segment('#', 1, supports_ansi_color),
        format_band_segment('x', 1, supports_ansi_color),
        format_band_segment('=', 1, supports_ansi_color),
        format_band_segment('-', 1, supports_ansi_color),
        format_band_segment(':', 1, supports_ansi_color),
        format_band_segment('.', 1, supports_ansi_color),
        format_band_segment('>', 1, supports_ansi_color),
    )
}

pub(super) fn format_band_day_row(row: &BandDayRow, supports_ansi_color: bool) -> String {
    let durations = row.durations;
    let categories = [
        ('#', durations.unavailable_seconds.max(0)),
        ('x', durations.elapsed_seconds.max(0)),
        ('=', durations.repetitive_seconds.max(0)),
        ('-', durations.non_repetitive_seconds.max(0)),
        (':', durations.rho_leeway_seconds.max(0)),
    ];
    let used_seconds = categories
        .iter()
        .fold(0_i64, |sum, (_, seconds)| sum.saturating_add(*seconds));
    let empty_seconds = BAND_SECONDS_PER_DAY.saturating_sub(used_seconds);
    let overflow_seconds = used_seconds.saturating_sub(BAND_SECONDS_PER_DAY);
    let mut bar = String::with_capacity(BAND_SEGMENTS);
    let mut cumulative_seconds = 0_i64;
    let mut previous_boundary = 0_usize;
    for (symbol, seconds) in categories.into_iter().chain([('.', empty_seconds)]) {
        cumulative_seconds = cumulative_seconds.saturating_add(seconds);
        let boundary = round_band_segment_count(cumulative_seconds.min(BAND_SECONDS_PER_DAY))
            .min(BAND_SEGMENTS);
        bar.push_str(&format_band_segment(
            symbol,
            boundary - previous_boundary,
            supports_ansi_color,
        ));
        previous_boundary = boundary;
    }
    let overflow = format_band_segment(
        '>',
        round_band_segment_count(overflow_seconds),
        supports_ansi_color,
    );
    format!(
        "{}({}) {} {} [{}]{}",
        row.date,
        weekday_jp(row.date.weekday()),
        format_band_cumulative_diff(row.accumulated_rho_diff_seconds, supports_ansi_color, 0),
        format_band_cumulative_diff(
            row.accumulated_free_diff_seconds,
            supports_ansi_color,
            BAND_FREE_COLOR
        ),
        bar,
        overflow,
    )
}

fn format_band_cumulative_diff(seconds: i64, supports_ansi_color: bool, zero_color: u8) -> String {
    let formatted = format_signed_seconds(seconds);
    if seconds == 0 {
        ansi_foreground(&formatted, zero_color, supports_ansi_color)
    } else if seconds > 0 {
        ansi_foreground(&formatted, DEADLINE_OVERRUN_COLOR, supports_ansi_color)
    } else {
        ansi_foreground(&formatted, BAND_FREE_COLOR, supports_ansi_color)
    }
}

pub(super) fn format_signed_seconds(seconds: i64) -> String {
    let sign = if seconds >= 0 { '+' } else { '-' };
    let absolute_minutes = seconds.unsigned_abs() / 60;
    format!(
        "{sign}{:02}:{:02}",
        absolute_minutes / 60,
        absolute_minutes % 60
    )
}

fn render_pack_display(
    writer: &mut dyn SchronuWriter,
    display: &PackDisplay,
) -> Result<(), std::io::Error> {
    let mode = if display.preview { "試算" } else { "反映" };
    writer.writeln_newline(&format!("[{mode}] {} 〜 {}", display.first, display.last))?;
    let total_work_seconds = display.rows.iter().map(|row| row.work_seconds).sum::<i64>();
    for row in &display.rows {
        writer.writeln_newline(&format!(
            "詰\t{}\t{}\t{}\t優先度{}\t{}\t{}",
            row.source_date,
            row.target_date,
            format_work_seconds_as_hours_minutes(row.work_seconds),
            row.priority,
            row.task_id,
            row.name,
        ))?;
        if let Some((until, id, name)) = &row.parent {
            writer.writeln_newline(&format!(
                "親保留\t{}\t{id}\t{name}",
                until.format("%Y-%m-%d %H:%M")
            ))?;
        }
    }
    if display.rows.is_empty() {
        writer.writeln_newline("[Info] 詰められるタスクはありません。")?;
    }
    writer.writeln_newline("余差累")?;
    let format_load = |value: Option<i64>| {
        value
            .map(format_signed_seconds)
            .unwrap_or_else(|| "予定なし".to_owned())
    };
    for (date, before, after) in &display.loads {
        writer.writeln_newline(&format!(
            "{date}\t{} → {}",
            format_load(*before),
            format_load(*after)
        ))?;
    }
    writer.writeln_newline(&format!(
        "詰: {}件 {}",
        display.rows.len(),
        format_work_seconds_as_hours_minutes(total_work_seconds)
    ))?;
    if display.preview {
        writer.writeln_newline("[試算] 保存していません。")?;
    }
    Ok(())
}

fn render_flatten_display(
    writer: &mut dyn SchronuWriter,
    display: &FlattenDisplay,
) -> Result<(), std::io::Error> {
    let total_work_seconds = display.rows.iter().map(|row| row.work_seconds).sum::<i64>();
    for row in &display.rows {
        writer.writeln_newline(&format!(
            "平\t{}\t{}\t{}\t優先度{}\t{}\t{}",
            row.source_date,
            row.target_date,
            format_work_seconds_as_hours_minutes(row.work_seconds),
            row.priority,
            row.task_id,
            row.name,
        ))?;
    }
    if !display.had_overload {
        writer.writeln_newline("[Info] 100%を超過している日はありません。")?;
        return Ok(());
    }
    let unresolved_suffix = if display.unresolved_days.is_empty() {
        String::new()
    } else {
        format!(" (未解消{}日)", display.unresolved_days.len())
    };
    writer.writeln_newline(&format!(
        "平: {}件 {}{}",
        display.rows.len(),
        format_work_seconds_as_hours_minutes(total_work_seconds),
        unresolved_suffix,
    ))?;
    if display.overflowed_task_count > 0 {
        writer.writeln_newline(&format!(
            "[Warn] 35日後の退避先は日次容量の上限を適用していません: {}件 {}",
            display.overflowed_task_count,
            format_work_seconds_as_hours_minutes(display.overflowed_work_seconds),
        ))?;
    }
    for unresolved in &display.unresolved_days {
        writer.writeln_newline(&format!(
            "[Warn] 平\t{}\t未解消 {}",
            unresolved.date,
            format_work_seconds_as_hours_minutes_rounded_up(unresolved.excess_work_seconds),
        ))?;
        for summary in &unresolved.reasons {
            writer.writeln_newline(&format!(
                "  {}: {}件",
                flatten_reason_label(summary.reason),
                summary.task_count,
            ))?;
            if let (Some(task_id), Some(task_name)) = (
                summary.representative_task_id,
                summary.representative_task_name.as_deref(),
            ) {
                writer.writeln_newline(&format!("    {task_id}\t{task_name}"))?;
            }
        }
    }
    Ok(())
}

fn format_work_seconds_as_hours_minutes_rounded_up(work_seconds: i64) -> String {
    let positive_seconds = work_seconds.max(0);
    let total_minutes = (positive_seconds + 59) / 60;
    format!("{:02}:{:02}", total_minutes / 60, total_minutes % 60)
}

fn flatten_reason_label(reason: FlattenReason) -> &'static str {
    match reason {
        FlattenReason::FixedStart => "開始時刻固定",
        FlattenReason::OnOtherSide => "相手待ち",
        FlattenReason::CrossesLogicalDate => "論理日境界をまたぐ",
        FlattenReason::ExceedsDailyCapacity => "1日の最大容量を超える",
        FlattenReason::OwnDeadline => "自身の期限により翌日06:00を維持できない",
        FlattenReason::RelatedDeadline => "仮延期によって関連taskの期限を超える",
        FlattenReason::Other => "その他",
    }
}

const FOCUS_PROGRESS_BAR_SEGMENTS: usize = 100;

fn render_focus_display(
    writer: &mut dyn SchronuWriter,
    display: &FocusDisplay,
) -> Result<(), std::io::Error> {
    let (estimated_work_seconds, actual_work_seconds, focus_started_at, now) = match display {
        FocusDisplay::Header {
            project_category,
            project_priority,
            task_attr,
        } => {
            writer.writeln_newline(&format_focused_task_header(
                *project_category,
                *project_priority,
            ))?;
            return writer.writeln_newline(&format!("{task_attr:?}"));
        }
        FocusDisplay::Timing {
            estimated_work_seconds,
            actual_work_seconds,
            focus_started_at,
            now,
        } => (
            estimated_work_seconds,
            actual_work_seconds,
            focus_started_at,
            now,
        ),
    };
    let focusing_seconds = (*now - *focus_started_at).num_seconds();
    let estimated_finish_at = *focus_started_at
        + Duration::seconds(estimated_work_seconds.saturating_sub(*actual_work_seconds));
    let left_duration = estimated_finish_at - *now;
    let focusing_minutes = focusing_seconds / 60 + 1;
    let remaining = if left_duration >= Duration::minutes(1) {
        format!("{} minutes left", left_duration.num_minutes())
    } else if left_duration >= Duration::zero() {
        format!("{} seconds left", left_duration.num_seconds())
    } else {
        format!("{} minutes over", -left_duration.num_minutes() + 1)
    };
    writer.writeln_newline(&format!(
        "{} (since {} until {}) focusing for {} minutes",
        remaining,
        focus_started_at.format("%H:%M:%S"),
        estimated_finish_at.format("%H:%M:%S"),
        focusing_minutes,
    ))?;
    writer.writeln_newline(&format_focus_progress(
        *estimated_work_seconds,
        *actual_work_seconds,
        focusing_seconds,
    ))?;
    Ok(())
}

pub(super) fn format_focused_task_header(
    project_category: Option<ProjectCategory>,
    project_priority: i64,
) -> String {
    format!(
        "focused task is: project_category={} project_priority={}",
        project_category_symbol(project_category),
        project_priority
    )
}

pub(super) fn format_focus_progress(
    estimated_work_seconds: i64,
    actual_work_seconds: i64,
    focusing_seconds: i64,
) -> String {
    if estimated_work_seconds <= 0 {
        return format!("[{}] --%", "-".repeat(FOCUS_PROGRESS_BAR_SEGMENTS));
    }
    let (actual_work_seconds, focusing_seconds) = if actual_work_seconds < 0 || focusing_seconds < 0
    {
        (
            actual_work_seconds.saturating_add(focusing_seconds).max(0),
            0,
        )
    } else {
        (actual_work_seconds, focusing_seconds)
    };
    let percentage = match calculate_session_progress(
        estimated_work_seconds,
        actual_work_seconds,
        focusing_seconds,
    ) {
        Ok(progress) => progress.progress_percent,
        Err(error) => {
            return format!(
                "[{}] --% ({error})",
                "-".repeat(FOCUS_PROGRESS_BAR_SEGMENTS)
            );
        }
    };
    let Some(percentage) = percentage else {
        return format!("[{}] --%", "-".repeat(FOCUS_PROGRESS_BAR_SEGMENTS));
    };
    let filled_segments = percentage.min(FOCUS_PROGRESS_BAR_SEGMENTS as i128) as usize;
    let overflow_segments = (percentage - 100).max(0) as usize;
    format!(
        "[{}{}]{} {}%",
        "█".repeat(filled_segments),
        "░".repeat(FOCUS_PROGRESS_BAR_SEGMENTS - filled_segments),
        ">".repeat(overflow_segments),
        percentage,
    )
}

pub(super) fn format_work_seconds_as_hours_minutes(work_seconds: i64) -> String {
    let total_minutes = work_seconds.max(0) / 60;
    format!("{:02}:{:02}", total_minutes / 60, total_minutes % 60)
}

fn format_calendar_day_row(row: &CalendarDayRow) -> String {
    let adjustable_rate = if row.adjustable_work_seconds == 0 {
        "     ".to_string()
    } else {
        format!(
            "({:02.0}%)",
            row.adjustable_work_seconds as f64 / (row.free_time_minutes as f64 * 60.0) * 100.0
        )
    };
    format!(
        "{}({})\t{:4.1}時間\t{}{}\t{:5.2}\t{}\t{}\t{}\t{:5.2}\t{}\t{}\t{:5.2}\t{:02}[タスク]",
        row.date,
        weekday_jp(row.date.weekday()),
        row.free_time_minutes as f64 / 60.0,
        format_signed_duration(row.free_time_diff_minutes, false),
        adjustable_rate,
        row.rho_diff,
        format_rho_goal_diff(row.rho_goal_diff_hours),
        format_signed_duration(row.accumulated_rho_goal_diff_minutes, true),
        format_signed_duration(row.deadline_diff_seconds / 60, false),
        row.deadline_ratio,
        format_signed_duration(row.accumulated_free_diff_minutes, true),
        format_non_repetitive_duration(row.non_repetitive_free_minutes),
        row.accumulated_rho_diff,
        row.task_count,
    )
}

fn format_rho_goal_diff(hours: f64) -> String {
    let sign = if hours > 0.0 { ' ' } else { '-' };
    let absolute_hours = hours.abs();
    let whole_hours = absolute_hours.floor();
    let minutes = (absolute_hours - whole_hours) * 60.0;
    format!("{sign}{whole_hours:.0}時間{minutes:02.0}分")
}

fn format_non_repetitive_duration(minutes: i64) -> String {
    let sign = if minutes >= 0 { ' ' } else { '-' };
    let absolute_minutes = minutes.abs();
    format!(
        "{sign}{:02}時間{:02}分",
        absolute_minutes / 60,
        absolute_minutes % 60
    )
}

fn format_signed_duration(minutes: i64, pad_hours: bool) -> String {
    let sign = if minutes > 0 { ' ' } else { '-' };
    let absolute_minutes = minutes.abs();
    let hours = absolute_minutes / 60;
    let minutes = absolute_minutes % 60;
    if pad_hours {
        format!("{sign}{hours:02}時間{minutes:02}分")
    } else {
        format!("{sign}{hours}時間{minutes:02}分")
    }
}

fn render_calendar_summary(
    writer: &mut dyn SchronuWriter,
    summary: &CalendarSummary,
) -> Result<(), std::io::Error> {
    writer.writeln_newline(&format!(
        "今のタスクが片付く日付: {}日後の{}",
        (summary.first_caught_up_date - summary.last_synced_date).num_days(),
        summary.first_caught_up_date,
    ))?;
    let max_sign = if summary.max_accumulated_free_diff_minutes >= 0 {
        ' '
    } else {
        '-'
    };
    writer.writeln_newline(&format!(
        "最大の累積時間: {}{:02}時間{:02}分 ({}), 最大のrhoの差: {:.2} ({}), 次にタスクを積める日付: {}日後の{} (-{}時間{:02}分)",
        max_sign,
        summary.max_accumulated_free_diff_minutes.abs() / 60,
        summary.max_accumulated_free_diff_minutes.abs() % 60,
        summary.max_accumulated_free_diff_date,
        summary.max_accumulated_rho_diff,
        summary.max_accumulated_rho_diff_date,
        (summary.first_leeway_date - summary.last_synced_date).num_days(),
        summary.first_leeway_date,
        summary.first_leeway_minutes.abs() / 60,
        summary.first_leeway_minutes.abs() % 60,
    ))?;
    writer.writeln_newline("")?;
    Ok(())
}

fn render_calendar_alerts(
    writer: &mut dyn SchronuWriter,
    alerts: CalendarAlerts,
) -> Result<(), std::io::Error> {
    let mut is_all_favorable = true;
    if let Some(issue) = alerts.today_deadline_issue {
        writer.writeln_newline(&format!(
            "[Crit] 【今日までの】〆切に間に合わないタスクが{}件あります。最初の対象日: {}, 最大超過: {}。【ただちに】`全 超`で対象を確認し、予定を前倒しするか〆切を調整してください。",
            issue.affected_count,
            issue.first_affected_date,
            format_alert_overrun(issue.max_overrun_seconds),
        ))?;
        is_all_favorable = false;
    }
    if let Some(issue) = alerts.today_capacity_issue {
        writer.writeln_newline(&format!(
            "[Crit] 【今日の】終了予定時刻を{}超過します。【ただちに】`尾`で候補を確認し、予定を減らすか明日以降へ延期してください。",
            format_alert_overrun(issue.max_overrun_seconds),
        ))?;
        is_all_favorable = false;
    } else if !alerts.has_today_new_task_leeway {
        writer.writeln_newline("[Warn] 脇道に逸れずに予定の遂行をしてください。見積もりを間違えたり突発タスクが発生したりした場合に終了予定時刻に間に合わなくなる可能性があります。")?;
        is_all_favorable = false;
    }
    if let Some(issue) = alerts.tomorrow_deadline_issue {
        writer.writeln_newline(&format!(
            "[Warn] 【明日の】〆切に間に合わないタスクが{}件あります。対象日: {}, 最大超過: {}。【今日中に】`全 超`で対象を確認し、予定を前倒しするか〆切を調整してください。",
            issue.affected_count,
            issue.first_affected_date,
            format_alert_overrun(issue.max_overrun_seconds),
        ))?;
        is_all_favorable = false;
    }
    if let Some(issue) = alerts.tomorrow_capacity_issue {
        writer.writeln_newline(&format!(
            "[Warn] 【明日の】終了予定時刻を{}超過します。【今日中に】`尾 明`で候補を確認し、予定を減らすかあさって以降へ延期してください。",
            format_alert_overrun(issue.max_overrun_seconds),
        ))?;
        is_all_favorable = false;
    }
    if let Some(issue) = alerts.weekly_deadline_issue {
        writer.writeln_newline(&format!(
            "[Warn] 【7日以内の】〆切に間に合わないタスクが{}件あります。最初の対象日: {}, 最大超過: {}。【近々】`全 超`で対象を確認し、予定を前倒しするか〆切を調整してください。",
            issue.affected_count,
            issue.first_affected_date,
            format_alert_overrun(issue.max_overrun_seconds),
        ))?;
        is_all_favorable = false;
    }
    if let Some(issue) = alerts.weekly_capacity_issue {
        writer.writeln_newline(&format!(
            "[Warn] 【7日以内の】終了予定時刻を超過する日が{}日あります。最初の超過日: {}, 最大超過: {}。【近々】`尾 週`で候補を確認し、予定を減らすか7日後以降へ延期してください。",
            issue.affected_count,
            issue.first_affected_date,
            format_alert_overrun(issue.max_overrun_seconds),
        ))?;
        is_all_favorable = false;
    }
    if is_all_favorable {
        writer.writeln_newline("[Info] 順調です。突発タスクに対応したり1日の終わり際にタスクを新しく積んだりする余裕があります。ひとまずは脇道に逸れずに予定の遂行をしてください。")?;
    }
    writer.writeln_newline("")?;
    Ok(())
}

fn format_alert_overrun(seconds: i64) -> String {
    let minutes = (seconds + 59) / 60;
    format!("{}時間{:02}分", minutes / 60, minutes % 60)
}

pub(super) fn format_task_list_row(row: &TaskListRow) -> String {
    match row {
        TaskListRow::Task(row) => format_task_list_task_row(row),
        TaskListRow::Projected(row) => format_task_list_task_row(row),
        TaskListRow::Gap { minutes } => format!(
            "---- ------------------------------------ - ---------- --------------------- - -- -- {minutes}分間の空き時間"
        ),
        TaskListRow::DayGap { days } => format_task_list_day_gap(*days),
        TaskListRow::DateBoundary => "-".repeat(TASK_LIST_DATE_BOUNDARY_WIDTH),
        TaskListRow::Message { text } => text.clone(),
    }
}

fn format_task_list_day_gap(days: i64) -> String {
    let description = format!("{days}日間の空き時間");
    let trailing_hyphen_count = TASK_LIST_DAY_GAP_WIDTH.saturating_sub(
        TASK_LIST_DATE_BOUNDARY_WIDTH + UnicodeWidthStr::width(description.as_str()),
    );
    format!(
        "{}{}{}",
        "-".repeat(TASK_LIST_DATE_BOUNDARY_WIDTH),
        description,
        "-".repeat(trailing_hyphen_count)
    )
}

fn format_task_list_row_for_display(row: &TaskListRow, supports_ansi_color: bool) -> String {
    match row {
        TaskListRow::Task(row) | TaskListRow::Projected(row) => {
            format_task_list_task_row_for_display(row, supports_ansi_color)
        }
        _ => format_task_list_row(row),
    }
}

fn format_task_list_task_row_for_display(
    row: &TaskListTaskRow,
    supports_ansi_color: bool,
) -> String {
    let mut columns = task_list_columns(row, TaskListIconMode::ApplyGiveUpCandidate);
    let task_color = match row.kind {
        TaskListTaskKind::Fixed => TASK_LIST_FIXED_COLOR,
        TaskListTaskKind::Repetitive => REPETITIVE_COLOR,
        TaskListTaskKind::NonRepetitive => NON_REPETITIVE_COLOR,
    };
    columns.task_name = ansi_foreground(&columns.task_name, task_color, supports_ansi_color);
    if let Some(icon_color) = match columns.icon.as_str() {
        "v" => Some(DEADLINE_OVERRUN_COLOR),
        "!" => Some(DEADLINE_TODAY_COLOR),
        "A" => Some(GIVE_UP_CANDIDATE_COLOR),
        _ => None,
    } {
        columns.icon = ansi_foreground(&columns.icon, icon_color, supports_ansi_color);
    }
    if let Some(deadline_color) = match row.icon.as_str() {
        "v" => Some(DEADLINE_OVERRUN_COLOR),
        "!" => Some(DEADLINE_TODAY_COLOR),
        _ if row.has_deadline => Some(FUTURE_DEADLINE_COLOR),
        _ => None,
    } {
        columns.deadline = ansi_foreground(&columns.deadline, deadline_color, supports_ansi_color);
    }
    format_task_list_columns(&columns)
}

pub(super) fn format_task_list_task_row(row: &TaskListTaskRow) -> String {
    let columns = task_list_columns(row, TaskListIconMode::ApplyGiveUpCandidate);
    format_task_list_columns(&columns)
}

pub(super) fn task_list_columns(
    row: &TaskListTaskRow,
    icon_mode: TaskListIconMode,
) -> TaskListColumns {
    let icon = match icon_mode {
        TaskListIconMode::Original => row.icon.clone(),
        TaskListIconMode::ApplyGiveUpCandidate if row.give_up_candidate => "A".to_string(),
        TaskListIconMode::ApplyGiveUpCandidate => row.icon.clone(),
    };
    TaskListColumns {
        ind: format!("{:04}", row.ind),
        task_id: row.task_id.to_string(),
        icon,
        deadline: row.deadline.clone(),
        estimated_datetime: format!(
            "{}({})-{}~{}",
            row.scheduled_start.format("%m/%d"),
            weekday_jp(row.scheduled_start.weekday()),
            row.scheduled_start.format("%H:%M"),
            row.scheduled_end.format("%H:%M"),
        ),
        rank: row.rank.to_string(),
        estimated_minutes: format!("{:02}", row.estimated_minutes),
        priority: format!("{:02}", row.priority),
        category: project_category_symbol(row.project_category).to_string(),
        task_name: row.task_name.clone(),
    }
}

pub(super) fn format_task_list_columns(columns: &TaskListColumns) -> String {
    format_spreadsheet_task_row(&SpreadsheetTaskRow {
        ind: &columns.ind,
        task_id: &columns.task_id,
        icon: &columns.icon,
        deadline: &columns.deadline,
        estimated_datetime: &columns.estimated_datetime,
        rank: &columns.rank,
        estimated_minutes: &columns.estimated_minutes,
        priority: &columns.priority,
        category: &columns.category,
        task_name: &columns.task_name,
    })
}

pub(super) fn weekday_jp(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "月",
        Weekday::Tue => "火",
        Weekday::Wed => "水",
        Weekday::Thu => "木",
        Weekday::Fri => "金",
        Weekday::Sat => "土",
        Weekday::Sun => "日",
    }
}

pub(super) fn project_category_symbol(project_category: Option<ProjectCategory>) -> &'static str {
    match project_category {
        Some(ProjectCategory::Earning) => "獲",
        Some(ProjectCategory::Sustaining) => "維",
        Some(ProjectCategory::Recovery) => "回",
        Some(ProjectCategory::Investment) => "資",
        Some(ProjectCategory::Consumption) => "消",
        None => "_",
    }
}

pub(super) fn format_task_category_summary(
    category_work_seconds: &[TaskCategoryWorkSeconds],
    denominator_seconds: i64,
) -> String {
    if category_work_seconds
        .iter()
        .map(|entry| entry.seconds)
        .sum::<i64>()
        == 0
    {
        return "予定カテゴリ: 予定なし".to_string();
    }
    let mut cumulative_seconds = 0;
    let parts = category_work_seconds
        .iter()
        .map(|entry| {
            cumulative_seconds += entry.seconds;
            format!(
                "{} {:.1}時間({} | {})",
                project_category_label(entry.project_category),
                entry.seconds as f64 / 3600.0,
                format_category_percentage(entry.seconds, denominator_seconds),
                format_category_percentage(cumulative_seconds, denominator_seconds),
            )
        })
        .collect::<Vec<_>>();
    format!("予定カテゴリ: {}", parts.join(" / "))
}

fn project_category_label(category: Option<ProjectCategory>) -> &'static str {
    match category {
        Some(ProjectCategory::Earning) => "獲得",
        Some(ProjectCategory::Sustaining) => "維持",
        Some(ProjectCategory::Recovery) => "回復",
        Some(ProjectCategory::Investment) => "投資",
        Some(ProjectCategory::Consumption) => "消費",
        None => "未分類",
    }
}

fn format_category_percentage(seconds: i64, denominator_seconds: i64) -> String {
    if denominator_seconds > 0 {
        format!(
            "{:.0}%",
            seconds as f64 / denominator_seconds as f64 * 100.0
        )
    } else if seconds > 0 {
        "inf%".to_string()
    } else {
        "0%".to_string()
    }
}

fn render_tree_display(
    writer: &mut dyn SchronuWriter,
    tree: &TreeDisplay,
) -> Result<(), std::io::Error> {
    match tree {
        TreeDisplay::Debug { rows } => {
            writer.write_all(b"\n")?;
            for row in rows {
                writer.writeln_newline(&row.debug)?;
            }
            writer.write_all(b"\n")?;
        }
        TreeDisplay::Ancestors { rows } => {
            writer.write_all(b"\n")?;
            for row in rows {
                let header = if row.level == 0 {
                    String::new()
                } else {
                    format!("{}`-- ", " ".repeat(4 * (row.level - 1)))
                };
                writer.writeln_newline(&format!(
                    "{header}{} [{}] {}m {}",
                    row.task_id,
                    row.first_available_date.format("%Y/%m/%d"),
                    row.estimated_minutes,
                    row.name,
                ))?;
            }
            writer.writeln_newline("")?;
        }
        TreeDisplay::Leaves { rows } => {
            for row in rows {
                writer.writeln_newline(&format!(
                    "{}\t{}\t{}",
                    row.remaining_count, row.project_name, row.task_debug,
                ))?;
            }
            writer.writeln_newline("")?;
        }
    }
    Ok(())
}

pub(super) fn render_plain_display_model(
    writer: &mut dyn Write,
    model: &DisplayModel,
) -> Result<(), std::io::Error> {
    struct PlainWriter<'a> {
        inner: &'a mut dyn Write,
    }

    impl Write for PlainWriter<'_> {
        fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
            self.inner.write(buffer)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.inner.flush()
        }
    }

    impl SchronuWriter for PlainWriter<'_> {
        fn writeln_newline(&mut self, message: &str) -> Result<(), std::io::Error> {
            writeln!(self.inner, "{message}")
        }
    }

    render_display_model(&mut PlainWriter { inner: writer }, model)
}

pub(super) struct ErrorCapturingWriter<'a> {
    inner: &'a mut dyn SchronuWriter,
    first_error: Option<std::io::Error>,
}

impl<'a> ErrorCapturingWriter<'a> {
    pub(super) fn new(inner: &'a mut dyn SchronuWriter) -> Self {
        Self {
            inner,
            first_error: None,
        }
    }

    pub(super) fn take_error(&mut self) -> Option<std::io::Error> {
        self.first_error.take()
    }

    fn capture(&mut self, error: std::io::Error) {
        if self.first_error.is_none() {
            self.first_error = Some(error);
        }
    }
}

impl Write for ErrorCapturingWriter<'_> {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        match self.inner.write(buffer) {
            Ok(written) => Ok(written),
            Err(error) => {
                self.capture(error);
                Ok(buffer.len())
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if let Err(error) = self.inner.flush() {
            self.capture(error);
        }
        Ok(())
    }
}

impl SchronuWriter for ErrorCapturingWriter<'_> {
    fn writeln_newline(&mut self, message: &str) -> Result<(), std::io::Error> {
        if let Err(error) = self.inner.writeln_newline(message) {
            self.capture(error);
        }
        Ok(())
    }

    fn supports_ansi_color(&self) -> bool {
        self.inner.supports_ansi_color()
    }
}

impl SchronuWriter for RawTerminal<Stdout> {
    fn writeln_newline(&mut self, message: &str) -> Result<(), std::io::Error> {
        writeln!(self, "{}{}", termion::cursor::Left(MAX_COL), message)
    }

    fn supports_ansi_color(&self) -> bool {
        true
    }
}

impl SchronuWriter for Stdout {
    fn writeln_newline(&mut self, message: &str) -> Result<(), std::io::Error> {
        writeln!(self, "{}", message)
    }

    fn supports_ansi_color(&self) -> bool {
        self.is_terminal()
    }
}

pub(super) fn writeln_newline(
    writer: &mut dyn SchronuWriter,
    message: &str,
) -> Result<(), std::io::Error> {
    writer.writeln_newline(message)
}
