use super::cli_syntax::{is_defer_day_unit, split_amount_and_unit};
use super::command::{
    is_relative_deadline_date, is_year_month_day, parse_deadline_time, parse_japanese_weekday,
    parse_month_day, parse_project_category_input, CommandKind, CommandParseError, DeferDate,
    DEADLINE_USAGE,
};
use super::handler::{
    DeferCommandContext, DeferCommandError, FinishPlacementCommandContext, HandlerError,
    NextUpResult, ProjectCommandContext, TaskAttributeCommandContext, TaskListOrder,
    TaskTreeCommandContext,
};
use super::renderer::{CompletedTaskReportDisplay, DisplayModel, TreeDisplay};
use super::view::{
    build_ancestor_tree_display, build_leaf_tree_display, build_show_all_tasks_display_with_config,
    build_tree_display, get_weekday_jp, TaskListDisplayOrder,
};
use crate::adapter::gateway::schronu_config::SchronuConfig;
use crate::application::completed_task_report::build_completed_task_report;
use crate::application::daily_capacity::LogicalDateTimePolicyExt;
use crate::application::daily_capacity::{find_defer_time_on_date, try_local_date_and_time};
use crate::application::flatten_use_case::{
    flatten_tasks_with_end_of_day_offset_minutes, FlattenResult,
};
use crate::application::interface::{FreeTimeManagerTrait, TaskRepositoryTrait};
use crate::application::pack_use_case::fill_leeway;
use crate::application::schedule_use_case::get_schedule;
use crate::application::task_use_case::{
    add_actual_work, breakdown_task, complete_task_with_sample_exclusion, complete_work_slice,
    create_repetition, create_task, defer_routine_task, defer_routine_task_at_first_available,
    defer_task, estimated_work_seconds_from_minutes, rename_task, set_category, set_deadline,
    set_estimate, validate_task_name, AddActualWorkInput, ApplicationError, BreakdownTaskInput,
    CompleteTaskInput, CompleteWorkSliceInput, CreateRepetitionInput, CreateTaskInput, TaskFactory,
};
use crate::entity::task::{
    extract_leaf_tasks_from_project, extract_leaf_tasks_from_project_with_pending, Status,
    TaskAttr, TaskHandle, TaskTreeError,
};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use regex::Regex;
use std::collections::HashSet;
use uuid::Uuid;

const MAX_ARRANGE_ESTIMATED_WORK_MINUTES: i64 = 1439;

#[cfg(test)]
pub(super) fn resolve_completed_logical_date(
    value: Option<&str>,
    now: DateTime<Local>,
) -> Result<NaiveDate, HandlerError> {
    resolve_completed_logical_date_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        value,
        now,
    )
}

pub(super) fn resolve_completed_logical_date_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    value: Option<&str>,
    now: DateTime<Local>,
) -> Result<NaiveDate, HandlerError> {
    let current = policy.try_logical_date(now)?;
    let Some(value) = value else {
        return Ok(current);
    };
    let invalid = || {
        HandlerError::Parse(CommandParseError::new(
            "済",
            "date",
            "M/DまたはYYYY/M/Dの有効な日付で指定してください",
            "済 [日付]",
        ))
    };
    let month_day_pattern = Regex::new(r"^(\d{1,2})/(\d{1,2})$").unwrap();
    if let Some(captures) = month_day_pattern.captures(value) {
        let month = captures[1].parse::<u32>().map_err(|_| invalid())?;
        let day = captures[2].parse::<u32>().map_err(|_| invalid())?;
        if NaiveDate::from_ymd_opt(2000, month, day).is_none() {
            return Err(invalid());
        }
        let mut year = current.year();
        // Gregorian leap-year rules repeat every 400 years. A valid month/day must therefore
        // resolve within this bound unless Chrono's representable range ends first.
        for _ in 0..=400 {
            if let Some(date) = NaiveDate::from_ymd_opt(year, month, day) {
                if date <= current {
                    return Ok(date);
                }
            }
            if year <= NaiveDate::MIN.year() {
                return Err(invalid());
            }
            year -= 1;
        }
        return Err(invalid());
    }
    let dated_pattern = Regex::new(r"^(\d{4})/(\d{1,2})/(\d{1,2})$").unwrap();
    if let Some(captures) = dated_pattern.captures(value) {
        let year = captures[1].parse::<i32>().map_err(|_| invalid())?;
        let month = captures[2].parse::<u32>().map_err(|_| invalid())?;
        let day = captures[3].parse::<u32>().map_err(|_| invalid())?;
        return NaiveDate::from_ymd_opt(year, month, day).ok_or_else(invalid);
    }
    Err(invalid())
}

#[cfg(test)]
pub(super) fn resolve_upcoming_mmdd(
    mmdd: &str,
    now: DateTime<Local>,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    resolve_upcoming_mmdd_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        mmdd,
        now,
    )
}

pub(super) fn resolve_upcoming_mmdd_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    mmdd: &str,
    now: DateTime<Local>,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    let Some((month, day)) = parse_month_day(mmdd) else {
        return Ok(None);
    };

    let validation_year = 2000 + now.year().rem_euclid(400);
    if NaiveDate::from_ymd_opt(validation_year, month, day).is_none() {
        return Ok(None);
    }
    let out_of_range = || ApplicationError::LogicalDateOutOfRange {
        operation: "upcoming_calendar_date",
        datetime: now,
    };
    let current_year_date =
        NaiveDate::from_ymd_opt(now.year(), month, day).ok_or_else(out_of_range)?;
    let current_year_start = policy.try_logical_date_start(current_year_date)?;
    if current_year_start >= now {
        return Ok(Some(current_year_start));
    }

    let next_year = now.year().checked_add(1).ok_or_else(out_of_range)?;
    let next_validation_year = 2000 + next_year.rem_euclid(400);
    if NaiveDate::from_ymd_opt(next_validation_year, month, day).is_none() {
        return Ok(None);
    }
    let next_year_date = NaiveDate::from_ymd_opt(next_year, month, day).ok_or_else(out_of_range)?;
    Ok(Some(policy.try_logical_date_start(next_year_date)?))
}

#[cfg(test)]
pub(super) fn resolve_upcoming_clear_or_gather_day(
    date: &str,
    now: DateTime<Local>,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    resolve_upcoming_clear_or_gather_day_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        date,
        now,
    )
}

pub(super) fn resolve_upcoming_clear_or_gather_day_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    date: &str,
    now: DateTime<Local>,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    if date == "明" {
        return Ok(Some(policy.try_next_logical_date_start(now)?));
    }

    let days_of_week = ["月", "火", "水", "木", "金", "土", "日"];
    if let Some(target_days_of_week_ind) = days_of_week.iter().position(|day| *day == date) {
        let logical_date = policy.try_logical_date(now)?;
        let now_days_of_week_ind = days_of_week
            .iter()
            .position(|day| *day == get_weekday_jp(&logical_date))
            .expect("logical weekday must be in the Japanese weekday table");
        let days_until_target =
            (7 + target_days_of_week_ind - now_days_of_week_ind) % days_of_week.len();
        let days = if days_until_target == 0 {
            7
        } else {
            days_until_target
        };

        let target_date = logical_date
            .checked_add_signed(Duration::days(days as i64))
            .ok_or(ApplicationError::LogicalDateOutOfRange {
                operation: "weekday_date",
                datetime: now,
            })?;
        let target_datetime = policy.try_logical_date_start(target_date)?;
        return Ok(Some(target_datetime));
    }

    resolve_upcoming_mmdd_with_policy(policy, date, now)
}

#[cfg(test)]
pub(super) fn resolve_show_all_pattern(
    pattern: &str,
    now: DateTime<Local>,
) -> Result<String, ApplicationError> {
    resolve_show_all_pattern_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        pattern,
        now,
    )
}

pub(super) fn resolve_show_all_pattern_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    pattern: &str,
    now: DateTime<Local>,
) -> Result<String, ApplicationError> {
    Ok(
        match resolve_upcoming_mmdd_with_policy(policy, pattern, now)? {
            Some(datetime) => datetime.format("%Y/%m/%d").to_string(),
            None => pattern.to_string(),
        },
    )
}

#[cfg(test)]
pub(super) fn parse_clear_or_gather_defer_to_datetime(
    cmd_str: &str,
    arg: &str,
    now: DateTime<Local>,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    parse_clear_or_gather_defer_to_datetime_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        cmd_str,
        arg,
        now,
    )
}

pub(super) fn parse_clear_or_gather_defer_to_datetime_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    cmd_str: &str,
    arg: &str,
    now: DateTime<Local>,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    let hhmm_reg = Regex::new(r"^(\d{1,2}):(\d{1,2})$").unwrap();
    if let Some(caps) = hhmm_reg.captures(arg) {
        let (Some(hour), Some(minute)) = (caps[1].parse::<u32>().ok(), caps[2].parse::<u32>().ok())
        else {
            return Ok(None);
        };
        let Some(calendar_time) = NaiveTime::from_hms_opt(hour % 24, minute, 0) else {
            return Ok(None);
        };
        let logical_date = policy.try_logical_date(now)?;
        let target_date = logical_date
            .checked_add_signed(Duration::days(i64::from(hour / 24)))
            .ok_or(ApplicationError::LogicalDateOutOfRange {
                operation: "clear_or_gather_time",
                datetime: now,
            })?;
        return Ok(Some(try_local_date_and_time(target_date, calendar_time)?));
    }

    let integer_reg = Regex::new(r"^\d+$").unwrap();
    if matches!(cmd_str, "空" | "clear" | "集" | "gather") && integer_reg.is_match(arg) {
        let Some(minutes) = arg.parse::<i64>().ok() else {
            return Ok(None);
        };
        let defer_to_datetime = Duration::try_minutes(minutes)
            .and_then(|duration| now.checked_add_signed(duration))
            .ok_or(ApplicationError::LogicalDateOutOfRange {
                operation: "clear_or_gather_minutes",
                datetime: now,
            })?;
        return Ok(Some(defer_to_datetime));
    }

    Ok(None)
}

type ClearOrGatherTimeRange = (DateTime<Local>, DateTime<Local>);

pub(super) fn resolve_dated_clear_or_gather_end_naive(
    schronu_day_start: NaiveDateTime,
    hour: i64,
    minute: u32,
) -> Option<NaiveDateTime> {
    let calendar_hour = u32::try_from(hour % 24).ok()?;
    let calendar_time = NaiveTime::from_hms_opt(calendar_hour, minute, 0)?;
    let calendar_duration = Duration::try_days(hour / 24)?;
    let mut target_date = schronu_day_start
        .date()
        .checked_add_signed(calendar_duration)?;
    let mut target = target_date.and_time(calendar_time);
    if target < schronu_day_start {
        target_date = target_date.checked_add_signed(Duration::days(1))?;
        target = target_date.and_time(calendar_time);
    }
    Some(target)
}

#[cfg(test)]
pub(super) fn parse_dated_clear_or_gather_time_range(
    time: &str,
    mmdd: &str,
    now: DateTime<Local>,
) -> Result<Option<ClearOrGatherTimeRange>, ApplicationError> {
    parse_dated_clear_or_gather_time_range_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        time,
        mmdd,
        now,
    )
}

pub(super) fn parse_dated_clear_or_gather_time_range_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    time: &str,
    mmdd: &str,
    now: DateTime<Local>,
) -> Result<Option<ClearOrGatherTimeRange>, ApplicationError> {
    let Some(schronu_day_start) =
        resolve_upcoming_clear_or_gather_day_with_policy(policy, mmdd, now)?
    else {
        return Ok(None);
    };
    let hhmm_reg = Regex::new(r"^(\d+):(\d{1,2})$").unwrap();
    let Some(caps) = hhmm_reg.captures(time) else {
        return Ok(None);
    };
    let (Some(hour), Some(minute)) = (caps[1].parse::<i64>().ok(), caps[2].parse::<u32>().ok())
    else {
        return Ok(None);
    };
    let Some(end_naive) =
        resolve_dated_clear_or_gather_end_naive(schronu_day_start.naive_local(), hour, minute)
    else {
        return Ok(None);
    };
    let end = try_local_date_and_time(end_naive.date(), end_naive.time())?;

    Ok((schronu_day_start < end).then_some((schronu_day_start, end)))
}

fn scheduled_leaves_on_schronu_day(
    task_repository: &dyn TaskRepositoryTrait,
    schronu_day_start: DateTime<Local>,
) -> Result<Vec<TaskHandle>, ApplicationError> {
    let policy = task_repository.logical_date_time_policy();
    let mut seen_ids = HashSet::new();
    let mut leaves = Vec::new();
    for scheduled in get_schedule(task_repository)? {
        let Some(task_id) = scheduled.actual_task_id() else {
            continue;
        };
        if !scheduled.is_leaf() {
            continue;
        }
        let scheduled_day_start =
            policy.try_logical_date_start(policy.try_logical_date(scheduled.scheduled_start)?)?;
        if scheduled_day_start != schronu_day_start || !seen_ids.insert(task_id) {
            continue;
        }
        let task = task_repository
            .get_by_id(task_id)
            .map_err(ApplicationError::TaskTree)?
            .ok_or(ApplicationError::TaskNotFound(task_id))?;
        leaves.push(task);
    }
    Ok(leaves)
}

fn execute_clear_or_gather(
    task_repository: &mut dyn TaskRepositoryTrait,
    kind: CommandKind,
    values: &[String],
) -> Result<(), ApplicationError> {
    let policy = task_repository.logical_date_time_policy();
    match values {
        [defer_to] => {
            let canonical_name = match kind {
                CommandKind::Clear => "空",
                CommandKind::Gather => "集",
                _ => return Ok(()),
            };
            let Some(defer_to_datetime) = parse_clear_or_gather_defer_to_datetime_with_policy(
                policy,
                canonical_name,
                defer_to,
                task_repository.get_last_synced_time(),
            )?
            else {
                return Ok(());
            };
            for project_root_task in task_repository.get_all_projects() {
                for leaf_task in extract_leaf_tasks_from_project_with_pending(project_root_task)
                    .map_err(ApplicationError::TaskTree)?
                {
                    let start_time = leaf_task
                        .get_start_time()
                        .map_err(ApplicationError::TaskTree)?;
                    let orig_status = leaf_task
                        .get_orig_status()
                        .map_err(ApplicationError::TaskTree)?;
                    let pending_until = leaf_task
                        .get_pending_until()
                        .map_err(ApplicationError::TaskTree)?;
                    match kind {
                        CommandKind::Clear
                            if start_time < defer_to_datetime
                                && (orig_status == Status::Todo
                                    || (orig_status == Status::Pending
                                        && pending_until < defer_to_datetime)) =>
                        {
                            leaf_task
                                .set_orig_status(Status::Pending)
                                .map_err(ApplicationError::TaskTree)?;
                            leaf_task
                                .set_pending_until(defer_to_datetime)
                                .map_err(ApplicationError::TaskTree)?;
                        }
                        CommandKind::Gather
                            if leaf_task.get_status().map_err(ApplicationError::TaskTree)?
                                == Status::Pending
                                && start_time < defer_to_datetime
                                && pending_until < defer_to_datetime =>
                        {
                            leaf_task
                                .set_orig_status(Status::Todo)
                                .map_err(ApplicationError::TaskTree)?;
                        }
                        _ => {}
                    }
                }
            }
        }
        [time, mmdd] => {
            let Some((schronu_day_start, end)) =
                parse_dated_clear_or_gather_time_range_with_policy(
                    policy,
                    time,
                    mmdd,
                    task_repository.get_last_synced_time(),
                )?
            else {
                return Ok(());
            };
            for task in scheduled_leaves_on_schronu_day(task_repository, schronu_day_start)? {
                let available_at = task
                    .first_available_time()
                    .map_err(ApplicationError::TaskTree)?;
                match kind {
                    CommandKind::Clear if available_at < end => {
                        task.set_orig_status(Status::Pending)
                            .map_err(ApplicationError::TaskTree)?;
                        task.set_pending_until(end)
                            .map_err(ApplicationError::TaskTree)?;
                    }
                    CommandKind::Gather
                        if available_at <= end
                            && task.get_orig_status().map_err(ApplicationError::TaskTree)?
                                == Status::Pending =>
                    {
                        task.set_pending_until(schronu_day_start)
                            .map_err(ApplicationError::TaskTree)?;
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn execute_next_up(
    focused_task_id_opt: &mut Option<Uuid>,
    focused_task_opt: &Option<TaskHandle>,
    new_task_name_str: &str,
    estimated_work_minutes_opt: &Option<i64>,
    task_factory: &mut TaskFactory<'_>,
) -> Result<Option<Uuid>, ApplicationError> {
    validate_task_name(new_task_name_str, "name")?;
    let estimated_work_seconds_opt = estimated_work_minutes_opt
        .map(estimated_work_seconds_from_minutes)
        .transpose()?;

    let Some(mut focused_task) = focused_task_opt.clone() else {
        return Ok(None);
    };
    let parent_task = focused_task
        .parent()
        .map_err(ApplicationError::TaskTree)?
        .ok_or(ApplicationError::TaskTree(TaskTreeError::RootOperation))?;

    // 親タスクの〆切を引き継ぐ
    let parent_deadline_time_opt = parent_task
        .get_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?;
    let parent_estimated_work_seconds_opt = estimated_work_seconds_opt
        .map(|new_task_estimated_work_seconds| {
            parent_task
                .get_estimated_work_seconds()
                .map(|parent_task_estimated_work_seconds| {
                    (parent_task_estimated_work_seconds - new_task_estimated_work_seconds).max(0)
                })
                .map_err(ApplicationError::TaskTree)
        })
        .transpose()?;

    let mut new_task_attr = task_factory.create_task_attr(new_task_name_str);
    new_task_attr
        .set_deadline_time_opt(parent_deadline_time_opt)
        .map_err(ApplicationError::TaskTree)?;

    if let Some(new_task_estimated_work_seconds) = estimated_work_seconds_opt {
        new_task_attr.set_estimated_work_seconds(new_task_estimated_work_seconds);
    }

    let new_task_id = *new_task_attr.get_id();
    focused_task
        .create_parent(new_task_attr)
        .map_err(ApplicationError::TaskTree)?;

    if let Some(parent_estimated_work_seconds) = parent_estimated_work_seconds_opt {
        parent_task
            .set_estimated_work_seconds(parent_estimated_work_seconds)
            .map_err(ApplicationError::TaskTree)?;
    }

    *focused_task_id_opt = Some(new_task_id);
    Ok(Some(new_task_id))
}

pub(super) fn execute_defer(
    task_repository: &mut dyn TaskRepositoryTrait,
    focused_task_id_opt: &mut Option<Uuid>,
    amount: i64,
    unit_str: &str,
) -> Result<(), ApplicationError> {
    let policy = task_repository.logical_date_time_policy();
    let now = task_repository.get_last_synced_time();
    let duration_out_of_range = || ApplicationError::LogicalDateOutOfRange {
        operation: "defer_pending_until",
        datetime: now,
    };
    let duration = match unit_str.chars().next() {
        // 日単位の延期は固定24時間ではなく、次の論理日開始を基準にする
        Some('日') | Some('d') => {
            let target = defer_logical_date_target_with_policy(policy, now, amount)?;
            target - now
        }
        Some('時') | Some('h') => Duration::try_hours(amount).ok_or_else(duration_out_of_range)?,
        Some('分') | Some('m') => {
            Duration::try_minutes(amount).ok_or_else(duration_out_of_range)?
        }
        // 誤入力した時に傷が浅いように、デフォルトは秒としておく
        _ => Duration::try_seconds(amount).ok_or_else(duration_out_of_range)?,
    };

    defer_focused_task(task_repository, focused_task_id_opt, || {
        now.checked_add_signed(duration)
            .ok_or_else(duration_out_of_range)
    })
}

fn defer_focused_task(
    task_repository: &mut dyn TaskRepositoryTrait,
    focused_task_id_opt: &mut Option<Uuid>,
    pending_until: impl FnOnce() -> Result<DateTime<Local>, ApplicationError>,
) -> Result<(), ApplicationError> {
    if let Some(task_id) = *focused_task_id_opt {
        defer_task(task_repository, task_id, pending_until()?)?;
        *focused_task_id_opt = None;
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn defer_logical_date_target(
    now: DateTime<Local>,
    amount: i64,
) -> Result<DateTime<Local>, ApplicationError> {
    defer_logical_date_target_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        now,
        amount,
    )
}

pub(super) fn defer_logical_date_target_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    now: DateTime<Local>,
    amount: i64,
) -> Result<DateTime<Local>, ApplicationError> {
    if amount <= 0 {
        return Ok(now);
    }

    let first_logical_date_start = policy.try_next_logical_date_start(now)?;
    let out_of_range = || ApplicationError::LogicalDateOutOfRange {
        operation: "defer_logical_dates",
        datetime: now,
    };
    let additional_days = amount.checked_sub(1).ok_or_else(out_of_range)?;
    let additional_duration = Duration::try_days(additional_days).ok_or_else(out_of_range)?;
    let target_date = first_logical_date_start
        .date_naive()
        .checked_add_signed(additional_duration)
        .ok_or_else(out_of_range)?;
    policy.try_logical_date_start(target_date)
}

fn seconds_until_next_logical_date_start_with_offset_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    now: DateTime<Local>,
    offset_seconds: i64,
) -> Result<i64, ApplicationError> {
    let next_logical_date_start = policy.try_next_logical_date_start(now)?;
    (next_logical_date_start - now)
        .num_seconds()
        .checked_add(offset_seconds)
        .ok_or(ApplicationError::LogicalDateOutOfRange {
            operation: "next_logical_date_start",
            datetime: now,
        })
}

fn days_until_defer_weekday_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    now: DateTime<Local>,
    weekday: Weekday,
) -> Result<i64, ApplicationError> {
    let days = weekday.days_since(policy.try_logical_date(now)?.weekday());
    Ok(i64::from(if days == 0 { 7 } else { days }))
}

fn seconds_until_defer_date(
    now: DateTime<Local>,
    target_start: DateTime<Local>,
) -> Result<i64, ApplicationError> {
    (target_start - now).num_seconds().checked_add(1).ok_or(
        ApplicationError::LogicalDateOutOfRange {
            operation: "defer_date",
            datetime: now,
        },
    )
}

pub(super) fn execute_defer_expression(
    task_repository: &mut dyn TaskRepositoryTrait,
    focused_task_id_opt: &mut Option<Uuid>,
    values: &[String],
) -> Result<(), DeferCommandError> {
    let policy = task_repository.logical_date_time_policy();
    match values {
        [amount, unit, ..] => {
            let amount = amount.parse::<i64>().map_err(|_| {
                DeferCommandError::Parse(CommandParseError::new(
                    "後",
                    "amount",
                    "整数で指定してください",
                    "後 <数値> <単位>",
                ))
            })?;
            execute_defer(
                task_repository,
                focused_task_id_opt,
                amount,
                &unit.to_lowercase(),
            )
            .map_err(DeferCommandError::from)
        }
        [value] => {
            let hhmm_reg = Regex::new(r"^(\d{1,2}):(\d{1,2})$").unwrap();
            let now = task_repository.get_last_synced_time();
            let seconds = if is_year_month_day(value) {
                match NaiveDate::parse_from_str(value, "%Y/%m/%d") {
                    Ok(date) => Some(seconds_until_defer_date(
                        now,
                        policy.try_logical_date_start(date)?,
                    )?),
                    Err(_) => None,
                }
            } else if let Some(defer_dst_time) =
                resolve_upcoming_mmdd_with_policy(policy, value, now)?
            {
                let seconds = (defer_dst_time - now).num_seconds() + 1;
                (seconds > 0).then_some(seconds)
            } else if let Some(captures) = hhmm_reg.captures(value) {
                let (Some(hour), Some(minute)) = (
                    captures[1].parse::<i64>().ok(),
                    captures[2].parse::<u32>().ok(),
                ) else {
                    return Ok(());
                };
                let Some(calendar_hour) = u32::try_from(hour % 24).ok() else {
                    return Ok(());
                };
                let Some(calendar_time) = NaiveTime::from_hms_opt(calendar_hour, minute, 0) else {
                    return Ok(());
                };
                let out_of_range = || ApplicationError::LogicalDateOutOfRange {
                    operation: "defer_time",
                    datetime: now,
                };
                let day_offset = Duration::try_days(hour / 24).ok_or_else(out_of_range)?;
                let target_date = now
                    .date_naive()
                    .checked_add_signed(day_offset)
                    .ok_or_else(out_of_range)?;
                let defer_dst_time = try_local_date_and_time(target_date, calendar_time)?;
                let seconds = (defer_dst_time - now)
                    .num_seconds()
                    .checked_add(1)
                    .ok_or_else(out_of_range)?;
                (seconds > 0).then_some(seconds)
            } else if let Some(weekday) = parse_japanese_weekday(value) {
                let offset_seconds = days_until_defer_weekday_with_policy(policy, now, weekday)?
                    .checked_sub(1)
                    .and_then(|days| days.checked_mul(86_400))
                    .and_then(|seconds| seconds.checked_add(1))
                    .ok_or(ApplicationError::LogicalDateOutOfRange {
                        operation: "next_logical_date_start",
                        datetime: now,
                    })?;
                Some(
                    seconds_until_next_logical_date_start_with_offset_with_policy(
                        policy,
                        now,
                        offset_seconds,
                    )?,
                )
            } else {
                let (amount, unit) = split_amount_and_unit(value);
                if let Ok(amount) = amount.parse::<i64>() {
                    execute_defer(
                        task_repository,
                        focused_task_id_opt,
                        amount,
                        &unit.to_lowercase(),
                    )?;
                }
                return Ok(());
            };

            if let Some(seconds) = seconds {
                execute_defer(task_repository, focused_task_id_opt, seconds, "秒")?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn advance_extrude_time(
    datetime: DateTime<Local>,
    step_days: u16,
    config: &SchronuConfig,
) -> Result<DateTime<Local>, ApplicationError> {
    let mut next = datetime
        .checked_add_signed(Duration::days(i64::from(step_days)))
        .ok_or(ApplicationError::LogicalDateOutOfRange {
            operation: "extrude_pending_until",
            datetime,
        })?;
    while config.extrude_skip_weekdays.contains(&next.weekday()) {
        next = next.checked_add_signed(Duration::days(1)).ok_or(
            ApplicationError::LogicalDateOutOfRange {
                operation: "extrude_pending_until",
                datetime: next,
            },
        )?;
    }
    Ok(next)
}

// Todoは自身を維持して操作時刻から、Pendingは自身の着手可能時刻から、親へ順にdeferしていく
fn execute_extrude_with_config(
    focused_task: &TaskHandle,
    operation_now: DateTime<Local>,
    step_days: u16,
    config: &SchronuConfig,
) -> Result<(), ApplicationError> {
    let status = focused_task
        .get_status()
        .map_err(ApplicationError::TaskTree)?;
    if status == Status::Done {
        return Ok(());
    }

    let ancestors = focused_task
        .list_all_parent_tasks_with_first_available_time()
        .map_err(ApplicationError::TaskTree)?;
    let Some(first_datetime) = ancestors.first().map(|(datetime, _)| *datetime) else {
        return Ok(());
    };
    let mut ancestors = ancestors.into_iter();
    let mut pending_until_datetime = match status {
        Status::Todo => {
            let _focused_task = ancestors.next();
            operation_now
        }
        Status::Pending => first_datetime,
        Status::Done => unreachable!("Done status returned above"),
    };
    let mut advance_before_setting = status == Status::Todo;
    let mut updates = Vec::new();

    for (_, task) in ancestors {
        if advance_before_setting {
            pending_until_datetime =
                advance_extrude_time(pending_until_datetime, step_days, config)?;
        }
        updates.push((task, pending_until_datetime));
        advance_before_setting = true;
    }

    for (task, pending_until_datetime) in updates {
        task.set_orig_status(Status::Pending)
            .map_err(ApplicationError::TaskTree)?;
        task.set_pending_until(pending_until_datetime)
            .map_err(ApplicationError::TaskTree)?;
    }
    Ok(())
}

fn defer_focused_routine(
    task_repository: &mut dyn TaskRepositoryTrait,
    focused_task_id_opt: &mut Option<Uuid>,
    defer: impl FnOnce(&mut dyn TaskRepositoryTrait, Uuid) -> Result<(), ApplicationError>,
) -> Result<(), ApplicationError> {
    let Some(focused_task_id) = *focused_task_id_opt else {
        return Ok(());
    };
    let Some(focused_task) = task_repository
        .get_by_id(focused_task_id)
        .map_err(ApplicationError::TaskTree)?
    else {
        return Ok(());
    };
    if focused_task
        .get_deadline_time_opt()
        .map_err(ApplicationError::TaskTree)?
        .is_none()
    {
        return Ok(());
    }
    let Some(parent_task) = focused_task.parent().map_err(ApplicationError::TaskTree)? else {
        return Ok(());
    };
    if parent_task
        .get_repetition_interval_days_opt()
        .map_err(ApplicationError::TaskTree)?
        .is_none()
    {
        return Ok(());
    }

    defer(task_repository, focused_task_id)?;
    *focused_task_id_opt = None;
    Ok(())
}

// 長期間未起動時に蓄積した未完了taskのうち、短周期(7日以内)のroutineを自動的に先送りする
// 24時間の閾値により締切直後のroutineを対象外とし、1日以上滞留したものだけに限定する
// 長周期のroutineは年次taskなど重要な予定を含み得るため、自動的には先送りしない
pub(super) fn execute_defer_all_frequent_routines(
    task_repository: &mut dyn TaskRepositoryTrait,
    focused_task_id_opt: &mut Option<Uuid>,
    _focused_task_opt: &Option<TaskHandle>,
) -> Result<(), ApplicationError> {
    const MAX_REPETITION_INTERVAL_DAYS: i64 = 7;
    const MIN_OVERDUE_HOURS: i64 = 24;
    let now = task_repository.get_last_synced_time();
    loop {
        let mut any_is_changed = false;

        // まず対象のタスクIDを収集して所有権のあるベクタに保持し、
        // その後でmut借用が必要な処理を行う (借用の競合を避ける)
        let candidate_task_ids: Vec<Uuid> = {
            let mut ids = Vec::new();
            for project_root_task in task_repository.get_all_projects().iter() {
                let leaf_tasks = extract_leaf_tasks_from_project(project_root_task)
                    .map_err(ApplicationError::TaskTree)?;
                for leaf_task in leaf_tasks.iter() {
                    if let Some(parent_task) =
                        leaf_task.parent().map_err(ApplicationError::TaskTree)?
                    {
                        if let Some(repetition_interval_days) = parent_task
                            .get_repetition_interval_days_opt()
                            .map_err(ApplicationError::TaskTree)?
                        {
                            if let Some(deadline_time) = leaf_task
                                .get_deadline_time_opt()
                                .map_err(ApplicationError::TaskTree)?
                            {
                                if repetition_interval_days <= MAX_REPETITION_INTERVAL_DAYS
                                    && now - deadline_time >= Duration::hours(MIN_OVERDUE_HOURS)
                                {
                                    ids.push(
                                        leaf_task.get_id().map_err(ApplicationError::TaskTree)?,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            ids
        };

        // 条件を満たす未完了の葉taskがなくなるまで、routineの先送りを適用する
        for task_id in candidate_task_ids.into_iter() {
            *focused_task_id_opt = Some(task_id);
            let orig_focused_task_id_opt = *focused_task_id_opt;
            defer_focused_routine(task_repository, focused_task_id_opt, defer_routine_task)?;

            // deferが成功してフォーカスが移ったら記録しておく
            if orig_focused_task_id_opt != *focused_task_id_opt {
                any_is_changed = true;
            }
        }

        if !any_is_changed {
            break;
        }
    }
    Ok(())
}

fn command_parse_error(
    command: &'static str,
    field: &'static str,
    reason: &'static str,
    usage: &'static str,
) -> HandlerError {
    HandlerError::Parse(CommandParseError::new(command, field, reason, usage))
}

#[cfg(test)]
pub(super) fn resolve_deadline_date(
    value: &str,
    now: DateTime<Local>,
) -> Result<String, HandlerError> {
    resolve_deadline_date_with_policy(
        crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        value,
        now,
    )
}

pub(super) fn resolve_deadline_date_with_policy(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    value: &str,
    now: DateTime<Local>,
) -> Result<String, HandlerError> {
    if value == "消" {
        return Ok(value.to_string());
    }
    if value.starts_with('今') {
        return Ok(policy.try_logical_date(now)?.format("%Y/%m/%d").to_string());
    }
    if value.starts_with('明') {
        return Ok(policy
            .try_next_logical_date_start(now)?
            .format("%Y/%m/%d")
            .to_string());
    }

    let days_of_week = ["月", "火", "水", "木", "金", "土", "日"];
    if days_of_week.contains(&value) {
        let today = policy.try_logical_date(now)?;
        let current_index = days_of_week
            .iter()
            .position(|day| *day == get_weekday_jp(&today))
            .expect("current weekday must be in the Japanese weekday table");
        let target_index = days_of_week
            .iter()
            .position(|day| *day == value)
            .expect("matched deadline weekday must be in the weekday table");
        let difference = (7 + target_index - current_index) % 7;
        let days = if difference == 0 {
            7
        } else {
            difference as i64
        };
        let deadline_date = today.checked_add_signed(Duration::days(days)).ok_or(
            ApplicationError::LogicalDateOutOfRange {
                operation: "deadline_weekday_date",
                datetime: now,
            },
        )?;
        return Ok(deadline_date.format("%Y/%m/%d").to_string());
    }

    let mmdd = Regex::new(r"^(\d{1,2})/(\d{1,2})$").expect("valid deadline regex");
    if let Some(captures) = mmdd.captures(value) {
        let invalid_deadline =
            || command_parse_error("〆", "deadline", "日時が不正です", DEADLINE_USAGE);
        let month = captures[1].parse::<u32>().map_err(|_| invalid_deadline())?;
        let day = captures[2].parse::<u32>().map_err(|_| invalid_deadline())?;
        let today = policy.try_logical_date(now)?;
        let validation_year = 2000 + today.year().rem_euclid(400);
        if NaiveDate::from_ymd_opt(validation_year, month, day).is_none() {
            return Err(invalid_deadline());
        }
        let out_of_range = || ApplicationError::LogicalDateOutOfRange {
            operation: "deadline_calendar_date",
            datetime: now,
        };
        let mut deadline_date =
            NaiveDate::from_ymd_opt(today.year(), month, day).ok_or_else(out_of_range)?;
        if deadline_date < today {
            let next_year = today.year().checked_add(1).ok_or_else(out_of_range)?;
            let next_validation_year = 2000 + next_year.rem_euclid(400);
            if NaiveDate::from_ymd_opt(next_validation_year, month, day).is_none() {
                return Err(invalid_deadline());
            }
            deadline_date =
                NaiveDate::from_ymd_opt(next_year, month, day).ok_or_else(out_of_range)?;
        }
        return Ok(deadline_date.format("%Y/%m/%d").to_string());
    }

    Ok(value.to_string())
}

fn resolve_deadline_time(
    deadline_values: &[String],
    now: DateTime<Local>,
    config: &SchronuConfig,
) -> Result<Option<DateTime<Local>>, HandlerError> {
    let policy = config.logical_date_time_policy();
    let invalid_datetime =
        || command_parse_error("〆", "deadline", "日時が不正です", DEADLINE_USAGE);
    let (date_value, explicit_time) = match deadline_values {
        [value] if value == "消" => return Ok(None),
        [value] => match parse_deadline_time(value) {
            Some(time) => (None, Some(time)),
            None => (Some(value.as_str()), None),
        },
        [first, second] => match (parse_deadline_time(first), parse_deadline_time(second)) {
            (Some(time), None) => (Some(second.as_str()), Some(time)),
            (None, Some(time)) => (Some(first.as_str()), Some(time)),
            _ => return Err(invalid_datetime()),
        },
        _ => return Err(invalid_datetime()),
    };

    let date = if let Some(value) = date_value {
        let deadline_date_str = resolve_deadline_date_with_policy(policy, value, now)?;
        NaiveDate::parse_from_str(&deadline_date_str, "%Y/%m/%d").map_err(|_| invalid_datetime())?
    } else {
        policy.try_logical_date(now)?
    };
    let (time, next_calendar_date) = explicit_time.unwrap_or((config.default_deadline_time, false));
    if explicit_time.is_some() && date_value.is_some_and(|value| !is_relative_deadline_date(value))
    {
        let date = if next_calendar_date {
            date.succ_opt()
                .ok_or(ApplicationError::LogicalDateOutOfRange {
                    operation: "deadline_time",
                    datetime: now,
                })?
        } else {
            date
        };
        Ok(Some(try_local_date_and_time(date, time)?))
    } else {
        Ok(Some(policy.try_logical_date_and_time(
            date,
            time,
            "deadline_time",
            now,
        )?))
    }
}

fn execute_arrange_children_estimates(
    focused_task_opt: &Option<TaskHandle>,
    estimated_minutes: Option<i64>,
    includes_zero_estimate: bool,
) -> Result<(), ApplicationError> {
    if estimated_minutes
        .is_some_and(|minutes| !(0..=MAX_ARRANGE_ESTIMATED_WORK_MINUTES).contains(&minutes))
    {
        return Ok(());
    }

    if let Some(focused_task) = focused_task_opt {
        if focused_task
            .get_repetition_interval_days_opt()
            .map_err(ApplicationError::TaskTree)?
            .is_some()
        {
            let children = focused_task
                .get_children()
                .map_err(ApplicationError::TaskTree)?;
            let mut targets = Vec::new();
            for child_task in children {
                if child_task
                    .get_status()
                    .map_err(ApplicationError::TaskTree)?
                    == Status::Done
                {
                    continue;
                }
                let seconds = child_task
                    .get_estimated_work_seconds()
                    .map_err(ApplicationError::TaskTree)?;
                if seconds != 0 || (estimated_minutes.is_some() && includes_zero_estimate) {
                    targets.push((child_task, seconds));
                }
            }
            if targets.is_empty() {
                return Ok(());
            }
            let estimated_seconds = match estimated_minutes {
                Some(minutes) => minutes * 60,
                None => {
                    let total: i128 = targets
                        .iter()
                        .map(|(_, seconds)| i128::from(*seconds))
                        .sum();
                    (total / targets.len() as i128) as i64
                }
            };
            for (child_task, _) in targets {
                child_task
                    .set_estimated_work_seconds(estimated_seconds)
                    .map_err(ApplicationError::TaskTree)?;
            }
        }
    }
    Ok(())
}

fn set_focused_task_actual_work_minutes(
    focused_task_opt: &Option<TaskHandle>,
    actual_work_minutes: i64,
) -> Result<(), ApplicationError> {
    let actual_work_seconds =
        actual_work_minutes
            .checked_mul(60)
            .ok_or(ApplicationError::InvalidInput {
                field: "actual_work_minutes",
                reason: "seconds conversion overflow",
            })?;
    if let Some(focused_task) = focused_task_opt.as_ref() {
        focused_task
            .set_actual_work_seconds(actual_work_seconds)
            .map_err(ApplicationError::TaskTree)?;
    }
    Ok(())
}

pub(super) fn set_focused_task_priority(
    focused_task_opt: &Option<TaskHandle>,
    priority: i64,
) -> Result<(), ApplicationError> {
    if let Some(focused_task) = focused_task_opt.as_ref() {
        focused_task
            .set_priority(priority)
            .map_err(ApplicationError::TaskTree)?;
    }
    Ok(())
}

pub(super) struct RuntimeTaskAttributeCommandContext<'a> {
    pub(super) task_repository: &'a mut dyn TaskRepositoryTrait,
    pub(super) focused_task_id_opt: &'a mut Option<Uuid>,
    pub(super) focus_started_datetime: &'a DateTime<Local>,
    pub(super) config: &'a SchronuConfig,
}

impl RuntimeTaskAttributeCommandContext<'_> {
    fn focused_task(&self) -> Result<Option<TaskHandle>, ApplicationError> {
        match *self.focused_task_id_opt {
            Some(id) => self
                .task_repository
                .get_by_id(id)
                .map_err(ApplicationError::TaskTree),
            None => Ok(None),
        }
    }
}

impl TaskAttributeCommandContext for RuntimeTaskAttributeCommandContext<'_> {
    fn rename(&mut self, name: &str) -> Result<(), ApplicationError> {
        if let Some(task_id) = *self.focused_task_id_opt {
            rename_task(self.task_repository, task_id, name)?;
        }
        Ok(())
    }

    fn set_deadline(&mut self, values: &[String]) -> Result<(), HandlerError> {
        let deadline_time = resolve_deadline_time(
            values,
            self.task_repository.get_last_synced_time(),
            self.config,
        )?;
        if let Some(task_id) = *self.focused_task_id_opt {
            set_deadline(self.task_repository, task_id, deadline_time)?;
        }
        Ok(())
    }

    fn set_estimate(&mut self, minutes: i64) -> Result<(), ApplicationError> {
        if let Some(task_id) = *self.focused_task_id_opt {
            let seconds = estimated_work_seconds_from_minutes(minutes)?;
            set_estimate(self.task_repository, task_id, seconds)?;
        }
        Ok(())
    }

    fn arrange(
        &mut self,
        minutes: Option<i64>,
        includes_zero_estimate: bool,
    ) -> Result<(), ApplicationError> {
        execute_arrange_children_estimates(&self.focused_task()?, minutes, includes_zero_estimate)
    }

    fn set_actual(&mut self, minutes: i64) -> Result<(), ApplicationError> {
        set_focused_task_actual_work_minutes(&self.focused_task()?, minutes)
    }

    fn set_priority(&mut self, priority: i64) -> Result<(), ApplicationError> {
        set_focused_task_priority(&self.focused_task()?, priority)
    }

    fn set_category(&mut self, value: &str) -> Result<(), HandlerError> {
        let project_category = parse_project_category_input(value).map_err(HandlerError::Parse)?;
        if let Some(task_id) = *self.focused_task_id_opt {
            set_category(self.task_repository, task_id, project_category)?;
        }
        Ok(())
    }

    fn add_work(&mut self, minutes: Option<i64>) -> Result<(), ApplicationError> {
        if let Some(task_id) = *self.focused_task_id_opt {
            let additional_actual_work_seconds = match minutes {
                Some(minutes) => minutes
                    .checked_mul(60)
                    .ok_or(ApplicationError::InvalidInput {
                        field: "additional_actual_work_seconds",
                        reason: "seconds conversion overflow",
                    })?,
                None => (self.task_repository.get_last_synced_time()
                    - *self.focus_started_datetime)
                    .num_seconds(),
            };
            add_actual_work(
                self.task_repository,
                AddActualWorkInput {
                    task_id,
                    additional_actual_work_seconds,
                    expected_actual_work_seconds: None,
                },
            )?;
            *self.focused_task_id_opt = None;
        }
        Ok(())
    }

    fn complete_work_slice(&mut self, minutes: Option<i64>) -> Result<(), ApplicationError> {
        let task_id = self
            .focused_task_id_opt
            .ok_or(ApplicationError::InvalidInput {
                field: "task_id",
                reason: "no focused task",
            })?;
        let finished_at = self.task_repository.get_last_synced_time();
        let work_seconds = match minutes {
            Some(minutes) => minutes
                .checked_mul(60)
                .ok_or(ApplicationError::InvalidInput {
                    field: "work_seconds",
                    reason: "seconds conversion overflow",
                })?,
            None => (finished_at - *self.focus_started_datetime).num_seconds(),
        };
        let mut next_id = Uuid::new_v4;
        let mut factory = TaskFactory::new(finished_at, &mut next_id);
        complete_work_slice(
            self.task_repository,
            CompleteWorkSliceInput {
                task_id,
                finished_at,
                work_seconds,
                expected_actual_work_seconds: None,
                source_started_at: None,
            },
            &mut factory,
        )?;
        *self.focused_task_id_opt = None;
        Ok(())
    }
}

pub(super) struct RuntimeDeferCommandContext<'a> {
    pub(super) task_repository: &'a mut dyn TaskRepositoryTrait,
    pub(super) free_time_manager: &'a mut dyn FreeTimeManagerTrait,
    pub(super) focused_task_id_opt: &'a mut Option<Uuid>,
    pub(super) config: &'a SchronuConfig,
}

impl RuntimeDeferCommandContext<'_> {
    fn focused_task(&self) -> Result<Option<TaskHandle>, ApplicationError> {
        match *self.focused_task_id_opt {
            Some(id) => self
                .task_repository
                .get_by_id(id)
                .map_err(ApplicationError::TaskTree),
            None => Ok(None),
        }
    }

    fn defer_on_logical_date(&mut self, date: NaiveDate) -> Result<(), DeferCommandError> {
        let now = self.task_repository.get_last_synced_time();
        defer_focused_task(self.task_repository, self.focused_task_id_opt, || {
            find_defer_time_on_date(
                date,
                now,
                self.free_time_manager,
                self.config.end_of_day_offset_minutes,
            )?
            .ok_or(ApplicationError::InvalidInput {
                field: "busy_time_slot",
                reason: "延期先の7論理日に空き時間がありません",
            })
        })?;
        Ok(())
    }
}

impl DeferCommandContext for RuntimeDeferCommandContext<'_> {
    fn defer(&mut self, amount: i64, unit: &str) -> Result<(), DeferCommandError> {
        if amount <= 0 || !is_defer_day_unit(unit) {
            return execute_defer(self.task_repository, self.focused_task_id_opt, amount, unit)
                .map_err(DeferCommandError::from);
        }

        let now = self.task_repository.get_last_synced_time();
        let target_start = defer_logical_date_target_with_policy(
            self.task_repository.logical_date_time_policy(),
            now,
            amount,
        )?;
        self.defer_on_logical_date(target_start.date_naive())
    }

    fn defer_on_date(&mut self, date: &DeferDate) -> Result<(), DeferCommandError> {
        let now = self.task_repository.get_last_synced_time();
        let target_date = match date {
            DeferDate::Tomorrow => return self.defer_next_morning(),
            DeferDate::Weekday(weekday) => {
                return self.defer(
                    days_until_defer_weekday_with_policy(
                        self.task_repository.logical_date_time_policy(),
                        now,
                        *weekday,
                    )?,
                    "日",
                );
            }
            DeferDate::MonthDay(value) => match resolve_upcoming_mmdd_with_policy(
                self.task_repository.logical_date_time_policy(),
                value,
                now,
            )? {
                Some(start) => start.date_naive(),
                None => return self.defer_expression(std::slice::from_ref(value)),
            },
            DeferDate::CalendarDate(date) => *date,
        };
        self.defer_on_logical_date(target_date)
    }

    fn defer_expression(&mut self, values: &[String]) -> Result<(), DeferCommandError> {
        execute_defer_expression(self.task_repository, self.focused_task_id_opt, values)
    }

    fn defer_next_morning(&mut self) -> Result<(), DeferCommandError> {
        self.defer(1, "日")
    }

    fn defer_next_week(&mut self) -> Result<(), DeferCommandError> {
        self.defer(7, "日")
    }

    fn defer_routine(&mut self) -> Result<(), ApplicationError> {
        defer_focused_routine(
            self.task_repository,
            self.focused_task_id_opt,
            |repository, task_id| {
                defer_routine_task_at_first_available(repository, task_id, self.free_time_manager)
            },
        )
    }

    fn defer_five_years(&mut self) -> Result<(), DeferCommandError> {
        let now = self.task_repository.get_last_synced_time();
        let seconds = seconds_until_next_logical_date_start_with_offset_with_policy(
            self.task_repository.logical_date_time_policy(),
            now,
            86400 * (7 * 52 * 5 - 1) + 1,
        )?;
        self.defer(seconds, "秒")
    }

    fn defer_all_frequent_routines(&mut self) -> Result<(), ApplicationError> {
        let focused_task = self.focused_task()?;
        execute_defer_all_frequent_routines(
            self.task_repository,
            self.focused_task_id_opt,
            &focused_task,
        )
    }

    fn prepare_escape(&mut self) -> Result<bool, ApplicationError> {
        if let Some(focused_task) = self.focused_task()? {
            let estimated_work_seconds = focused_task
                .get_estimated_work_seconds()
                .map_err(ApplicationError::TaskTree)?;
            focused_task
                .set_estimated_work_seconds(estimated_work_seconds * 2)
                .map_err(ApplicationError::TaskTree)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn extrude(&mut self, step_days: Option<u16>) -> Result<(), ApplicationError> {
        let Some(step_days) = step_days else {
            return Ok(());
        };
        let focused_task = self.focused_task()?;
        let Some(task) = focused_task.as_ref() else {
            return Ok(());
        };
        execute_extrude_with_config(
            task,
            self.task_repository.get_last_synced_time(),
            step_days,
            self.config,
        )
    }

    fn clear_or_gather(
        &mut self,
        kind: CommandKind,
        values: &[String],
    ) -> Result<(), ApplicationError> {
        execute_clear_or_gather(self.task_repository, kind, values)
    }
}

pub(super) struct RuntimeTaskTreeCommandContext<'repository, 'factory, 'generator> {
    pub(super) task_repository: &'repository mut dyn TaskRepositoryTrait,
    pub(super) free_time_manager: &'repository mut dyn FreeTimeManagerTrait,
    pub(super) focused_task_id_opt: &'repository mut Option<Uuid>,
    pub(super) task_factory: &'factory mut TaskFactory<'generator>,
    pub(super) config: &'repository SchronuConfig,
}

impl RuntimeTaskTreeCommandContext<'_, '_, '_> {
    fn focused_task(&self) -> Result<Option<TaskHandle>, ApplicationError> {
        match *self.focused_task_id_opt {
            Some(id) => self
                .task_repository
                .get_by_id(id)
                .map_err(ApplicationError::TaskTree),
            None => Ok(None),
        }
    }
}

impl TaskTreeCommandContext for RuntimeTaskTreeCommandContext<'_, '_, '_> {
    fn show_tree(&mut self) -> Result<TreeDisplay, ApplicationError> {
        build_tree_display(&self.focused_task()?)
    }

    fn show_ancestor(&mut self) -> Result<TreeDisplay, ApplicationError> {
        build_ancestor_tree_display(&self.focused_task()?)
    }

    fn focus_root(&mut self) -> Result<(), ApplicationError> {
        if let Some(focused_task) = self.focused_task()? {
            let root_task = focused_task.root().map_err(ApplicationError::TaskTree)?;
            *self.focused_task_id_opt =
                Some(root_task.get_id().map_err(ApplicationError::TaskTree)?);
        }
        Ok(())
    }

    fn show_leaves(&mut self) -> Result<TreeDisplay, ApplicationError> {
        build_leaf_tree_display(self.task_repository)
    }

    fn show_task_list(
        &mut self,
        pattern: Option<&str>,
        order: TaskListOrder,
        resolve_pattern: bool,
    ) -> Result<DisplayModel, ApplicationError> {
        let pattern = pattern
            .map(|pattern| {
                if resolve_pattern {
                    resolve_show_all_pattern_with_policy(
                        self.task_repository.logical_date_time_policy(),
                        pattern,
                        self.task_repository.get_last_synced_time(),
                    )
                } else {
                    Ok(pattern.to_string())
                }
            })
            .transpose()?;
        let order = match (order, resolve_pattern) {
            (TaskListOrder::ScheduledStartDesc, true) => {
                TaskListDisplayOrder::ScheduledStartDescWithDateGrouping
            }
            (TaskListOrder::ScheduledStartDesc, false) => TaskListDisplayOrder::ScheduledStartDesc,
            (TaskListOrder::LowPriorityTail, _) => TaskListDisplayOrder::LowPriorityTail,
        };
        build_show_all_tasks_display_with_config(
            self.focused_task_id_opt,
            self.task_repository,
            self.free_time_manager,
            &pattern,
            order,
            self.config,
        )
    }

    fn focus(&mut self, task_id: Uuid) {
        *self.focused_task_id_opt = Some(task_id);
    }

    fn pick(&mut self, task_id: Option<Uuid>) -> Result<(), ApplicationError> {
        let Some(task_id) = task_id.or(*self.focused_task_id_opt) else {
            return Ok(());
        };
        *self.focused_task_id_opt = Some(task_id);
        if let Some(task) = self
            .task_repository
            .get_by_id(task_id)
            .map_err(ApplicationError::TaskTree)?
        {
            task.set_orig_status(Status::Todo)
                .map_err(ApplicationError::TaskTree)?;
        }
        Ok(())
    }

    fn focus_parent(&mut self) -> Result<(), ApplicationError> {
        if let Some(focused_task) = self.focused_task()? {
            if let Some(parent_task) = focused_task.parent().map_err(ApplicationError::TaskTree)? {
                *self.focused_task_id_opt =
                    Some(parent_task.get_id().map_err(ApplicationError::TaskTree)?);
            }
        }
        Ok(())
    }

    fn focus_children(&mut self) -> Result<Option<DisplayModel>, ApplicationError> {
        let focused_task_opt = self.focused_task()?;
        if let Some(focused_task) = focused_task_opt.as_ref() {
            let children = focused_task
                .get_children()
                .map_err(ApplicationError::TaskTree)?
                .into_iter()
                .filter_map(|child| match child.get_status() {
                    Ok(Status::Done) => None,
                    Ok(_) => Some(Ok(child)),
                    Err(error) => Some(Err(error)),
                })
                .collect::<Result<Vec<_>, _>>()
                .map_err(ApplicationError::TaskTree)?;
            match children.as_slice() {
                [child] => {
                    *self.focused_task_id_opt =
                        Some(child.get_id().map_err(ApplicationError::TaskTree)?);
                }
                [_, _, ..] => {
                    return Ok(Some(DisplayModel::Tree(build_tree_display(
                        &focused_task_opt,
                    )?)));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    fn focus_deepest(&mut self) -> Result<Option<DisplayModel>, ApplicationError> {
        let Some(focused_task) = self.focused_task()? else {
            return Ok(None);
        };
        let mut deepest_task = focused_task;
        loop {
            let children = deepest_task
                .get_children()
                .map_err(ApplicationError::TaskTree)?
                .into_iter()
                .filter_map(|child| match child.get_status() {
                    Ok(Status::Done) => None,
                    Ok(_) => Some(Ok(child)),
                    Err(error) => Some(Err(error)),
                })
                .collect::<Result<Vec<_>, _>>()
                .map_err(ApplicationError::TaskTree)?;
            let [only_child] = children.as_slice() else {
                break;
            };
            deepest_task = only_child.clone();
        }
        *self.focused_task_id_opt =
            Some(deepest_task.get_id().map_err(ApplicationError::TaskTree)?);
        if deepest_task
            .get_children()
            .map_err(ApplicationError::TaskTree)?
            .len()
            > 1
        {
            return Ok(Some(DisplayModel::Tree(build_tree_display(&Some(
                deepest_task,
            ))?)));
        }
        Ok(None)
    }

    fn next_up(
        &mut self,
        name: &str,
        estimated_minutes: Option<i64>,
    ) -> Result<NextUpResult, ApplicationError> {
        let focused_task_opt = self.focused_task()?;
        let result = execute_next_up(
            self.focused_task_id_opt,
            &focused_task_opt,
            name,
            &estimated_minutes,
            self.task_factory,
        );
        match result {
            Ok(_) => Ok(NextUpResult::NoDisplay),
            Err(error) => Ok(NextUpResult::ReportedError(error)),
        }
    }
}

pub(super) struct CliCommandContext<'repository, 'factory, 'generator> {
    pub(super) task_repository: &'repository mut dyn TaskRepositoryTrait,
    pub(super) free_time_manager: &'repository mut dyn FreeTimeManagerTrait,
    pub(super) focused_task_id_opt: &'repository mut Option<Uuid>,
    pub(super) task_factory: &'factory mut TaskFactory<'generator>,
    pub(super) focus_started_datetime: DateTime<Local>,
    pub(super) config: &'repository SchronuConfig,
}

impl ProjectCommandContext for CliCommandContext<'_, '_, '_> {
    fn logical_date_time_policy(&self) -> crate::entity::datetime::LogicalDateTimePolicy {
        self.task_repository.logical_date_time_policy()
    }
    fn last_synced_time(&self) -> DateTime<Local> {
        self.task_repository.get_last_synced_time()
    }

    fn focused_task(&mut self) -> Result<Option<TaskHandle>, ApplicationError> {
        match *self.focused_task_id_opt {
            Some(id) => self
                .task_repository
                .get_by_id(id)
                .map_err(ApplicationError::TaskTree),
            None => Ok(None),
        }
    }

    fn create_task(&mut self, input: CreateTaskInput) -> Result<Uuid, ApplicationError> {
        create_task(self.task_repository, input, self.task_factory)
    }

    fn breakdown_task(&mut self, input: BreakdownTaskInput) -> Result<Vec<Uuid>, ApplicationError> {
        breakdown_task(self.task_repository, input, self.task_factory)
    }

    fn create_task_attr(&mut self, name: &str) -> TaskAttr {
        self.task_factory.create_task_attr(name)
    }

    fn create_repetition(
        &mut self,
        mut input: CreateRepetitionInput,
    ) -> Result<Vec<Uuid>, ApplicationError> {
        input
            .deadline_time
            .get_or_insert(self.config.default_deadline_time);
        create_repetition(self.task_repository, input, self.task_factory)
    }

    fn focused_task_id(&self) -> Option<Uuid> {
        *self.focused_task_id_opt
    }

    fn set_focused_task_id(&mut self, task_id_opt: Option<Uuid>) {
        *self.focused_task_id_opt = task_id_opt;
    }

    fn completed_task_report(
        &mut self,
        logical_date: NaiveDate,
    ) -> Result<CompletedTaskReportDisplay, ApplicationError> {
        Ok(CompletedTaskReportDisplay {
            report: build_completed_task_report(
                self.task_repository,
                self.free_time_manager,
                logical_date,
                self.config.end_of_day_offset_minutes,
            )?,
        })
    }
}

impl TaskAttributeCommandContext for CliCommandContext<'_, '_, '_> {
    fn rename(&mut self, name: &str) -> Result<(), ApplicationError> {
        let mut context = RuntimeTaskAttributeCommandContext {
            task_repository: self.task_repository,
            focused_task_id_opt: self.focused_task_id_opt,
            focus_started_datetime: &self.focus_started_datetime,
            config: self.config,
        };
        context.rename(name)
    }

    fn set_deadline(&mut self, values: &[String]) -> Result<(), HandlerError> {
        let mut context = RuntimeTaskAttributeCommandContext {
            task_repository: self.task_repository,
            focused_task_id_opt: self.focused_task_id_opt,
            focus_started_datetime: &self.focus_started_datetime,
            config: self.config,
        };
        context.set_deadline(values)
    }

    fn set_estimate(&mut self, minutes: i64) -> Result<(), ApplicationError> {
        let mut context = RuntimeTaskAttributeCommandContext {
            task_repository: self.task_repository,
            focused_task_id_opt: self.focused_task_id_opt,
            focus_started_datetime: &self.focus_started_datetime,
            config: self.config,
        };
        context.set_estimate(minutes)
    }

    fn arrange(
        &mut self,
        minutes: Option<i64>,
        includes_zero_estimate: bool,
    ) -> Result<(), ApplicationError> {
        let mut context = RuntimeTaskAttributeCommandContext {
            task_repository: self.task_repository,
            focused_task_id_opt: self.focused_task_id_opt,
            focus_started_datetime: &self.focus_started_datetime,
            config: self.config,
        };
        context.arrange(minutes, includes_zero_estimate)
    }

    fn set_actual(&mut self, minutes: i64) -> Result<(), ApplicationError> {
        let mut context = RuntimeTaskAttributeCommandContext {
            task_repository: self.task_repository,
            focused_task_id_opt: self.focused_task_id_opt,
            focus_started_datetime: &self.focus_started_datetime,
            config: self.config,
        };
        context.set_actual(minutes)
    }

    fn set_priority(&mut self, priority: i64) -> Result<(), ApplicationError> {
        let mut context = RuntimeTaskAttributeCommandContext {
            task_repository: self.task_repository,
            focused_task_id_opt: self.focused_task_id_opt,
            focus_started_datetime: &self.focus_started_datetime,
            config: self.config,
        };
        context.set_priority(priority)
    }

    fn set_category(&mut self, value: &str) -> Result<(), HandlerError> {
        let mut context = RuntimeTaskAttributeCommandContext {
            task_repository: self.task_repository,
            focused_task_id_opt: self.focused_task_id_opt,
            focus_started_datetime: &self.focus_started_datetime,
            config: self.config,
        };
        context.set_category(value)
    }

    fn add_work(&mut self, minutes: Option<i64>) -> Result<(), ApplicationError> {
        let mut context = RuntimeTaskAttributeCommandContext {
            task_repository: self.task_repository,
            focused_task_id_opt: self.focused_task_id_opt,
            focus_started_datetime: &self.focus_started_datetime,
            config: self.config,
        };
        context.add_work(minutes)
    }

    fn complete_work_slice(&mut self, minutes: Option<i64>) -> Result<(), ApplicationError> {
        let mut context = RuntimeTaskAttributeCommandContext {
            task_repository: self.task_repository,
            focused_task_id_opt: self.focused_task_id_opt,
            focus_started_datetime: &self.focus_started_datetime,
            config: self.config,
        };
        context.complete_work_slice(minutes)
    }
}

impl CliCommandContext<'_, '_, '_> {
    fn defer_context(&mut self) -> RuntimeDeferCommandContext<'_> {
        RuntimeDeferCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            config: self.config,
        }
    }
}

impl DeferCommandContext for CliCommandContext<'_, '_, '_> {
    fn defer(&mut self, amount: i64, unit: &str) -> Result<(), DeferCommandError> {
        self.defer_context().defer(amount, unit)
    }

    fn defer_on_date(&mut self, date: &DeferDate) -> Result<(), DeferCommandError> {
        self.defer_context().defer_on_date(date)
    }

    fn defer_expression(&mut self, values: &[String]) -> Result<(), DeferCommandError> {
        self.defer_context().defer_expression(values)
    }

    fn defer_next_morning(&mut self) -> Result<(), DeferCommandError> {
        self.defer_context().defer_next_morning()
    }

    fn defer_next_week(&mut self) -> Result<(), DeferCommandError> {
        self.defer_context().defer_next_week()
    }

    fn defer_routine(&mut self) -> Result<(), ApplicationError> {
        self.defer_context().defer_routine()
    }

    fn defer_five_years(&mut self) -> Result<(), DeferCommandError> {
        self.defer_context().defer_five_years()
    }

    fn defer_all_frequent_routines(&mut self) -> Result<(), ApplicationError> {
        self.defer_context().defer_all_frequent_routines()
    }

    fn prepare_escape(&mut self) -> Result<bool, ApplicationError> {
        self.defer_context().prepare_escape()
    }

    fn extrude(&mut self, step_days: Option<u16>) -> Result<(), ApplicationError> {
        self.defer_context().extrude(step_days)
    }

    fn clear_or_gather(
        &mut self,
        kind: CommandKind,
        values: &[String],
    ) -> Result<(), ApplicationError> {
        self.defer_context().clear_or_gather(kind, values)
    }
}

impl FinishPlacementCommandContext for CliCommandContext<'_, '_, '_> {
    fn placement_policy(&self) -> crate::entity::datetime::LogicalDateTimePolicy {
        self.task_repository.logical_date_time_policy()
    }
    fn last_synced_time(&self) -> DateTime<Local> {
        self.task_repository.get_last_synced_time()
    }

    fn focus_started_datetime(&self) -> DateTime<Local> {
        self.focus_started_datetime
    }

    fn focused_task(&self) -> Result<Option<TaskHandle>, ApplicationError> {
        match *self.focused_task_id_opt {
            Some(task_id) => self
                .task_repository
                .get_by_id(task_id)
                .map_err(ApplicationError::TaskTree),
            None => Ok(None),
        }
    }

    fn show_focused_tree(&mut self) -> Result<TreeDisplay, ApplicationError> {
        build_tree_display(&FinishPlacementCommandContext::focused_task(self)?)
    }

    fn complete_focused_task(
        &mut self,
        input: CompleteTaskInput,
        exclude_from_duration_statistics: bool,
    ) -> Result<Option<Uuid>, ApplicationError> {
        complete_task_with_sample_exclusion(
            self.task_repository,
            input,
            exclude_from_duration_statistics,
            self.task_factory,
            self.free_time_manager,
            self.config.end_of_day_offset_minutes,
        )
        .map(|output| output.next_focus_task_id)
    }

    fn set_focused_task_id(&mut self, task_id_opt: Option<Uuid>) {
        *self.focused_task_id_opt = task_id_opt;
    }

    fn pack(
        &mut self,
        last: NaiveDate,
        preview: bool,
    ) -> Result<fill_leeway::Plan, ApplicationError> {
        let plan = fill_leeway::plan(
            self.task_repository,
            self.free_time_manager,
            last,
            self.config.end_of_day_offset_minutes,
        )?;
        if !preview {
            fill_leeway::apply(self.task_repository, &plan)?;
        }
        Ok(plan)
    }

    fn flatten(&mut self) -> Result<FlattenResult, ApplicationError> {
        flatten_tasks_with_end_of_day_offset_minutes(
            self.task_repository,
            self.free_time_manager,
            self.config.end_of_day_offset_minutes,
        )
    }
}

impl TaskTreeCommandContext for CliCommandContext<'_, '_, '_> {
    fn show_tree(&mut self) -> Result<TreeDisplay, ApplicationError> {
        RuntimeTaskTreeCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            task_factory: self.task_factory,
            config: self.config,
        }
        .show_tree()
    }

    fn show_ancestor(&mut self) -> Result<TreeDisplay, ApplicationError> {
        RuntimeTaskTreeCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            task_factory: self.task_factory,
            config: self.config,
        }
        .show_ancestor()
    }

    fn focus_root(&mut self) -> Result<(), ApplicationError> {
        RuntimeTaskTreeCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            task_factory: self.task_factory,
            config: self.config,
        }
        .focus_root()
    }

    fn show_leaves(&mut self) -> Result<TreeDisplay, ApplicationError> {
        RuntimeTaskTreeCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            task_factory: self.task_factory,
            config: self.config,
        }
        .show_leaves()
    }

    fn show_task_list(
        &mut self,
        pattern: Option<&str>,
        order: TaskListOrder,
        resolve_pattern: bool,
    ) -> Result<DisplayModel, ApplicationError> {
        RuntimeTaskTreeCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            task_factory: self.task_factory,
            config: self.config,
        }
        .show_task_list(pattern, order, resolve_pattern)
    }

    fn focus(&mut self, task_id: Uuid) {
        *self.focused_task_id_opt = Some(task_id);
    }

    fn pick(&mut self, task_id: Option<Uuid>) -> Result<(), ApplicationError> {
        RuntimeTaskTreeCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            task_factory: self.task_factory,
            config: self.config,
        }
        .pick(task_id)
    }

    fn focus_parent(&mut self) -> Result<(), ApplicationError> {
        RuntimeTaskTreeCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            task_factory: self.task_factory,
            config: self.config,
        }
        .focus_parent()
    }

    fn focus_children(&mut self) -> Result<Option<DisplayModel>, ApplicationError> {
        RuntimeTaskTreeCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            task_factory: self.task_factory,
            config: self.config,
        }
        .focus_children()
    }

    fn focus_deepest(&mut self) -> Result<Option<DisplayModel>, ApplicationError> {
        RuntimeTaskTreeCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            task_factory: self.task_factory,
            config: self.config,
        }
        .focus_deepest()
    }

    fn next_up(
        &mut self,
        name: &str,
        estimated_minutes: Option<i64>,
    ) -> Result<NextUpResult, ApplicationError> {
        RuntimeTaskTreeCommandContext {
            task_repository: self.task_repository,
            free_time_manager: self.free_time_manager,
            focused_task_id_opt: self.focused_task_id_opt,
            task_factory: self.task_factory,
            config: self.config,
        }
        .next_up(name, estimated_minutes)
    }
}

#[cfg(test)]
mod deadline_resolution_tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn 日付だけの締切は設定された既定時刻を使う() {
        let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
        for (hour, expected_day) in [(19, 21), (1, 22)] {
            let config = SchronuConfig {
                default_deadline_time: NaiveTime::from_hms_opt(hour, 0, 0).unwrap(),
                ..SchronuConfig::default()
            };
            let actual = resolve_deadline_time(&["9/21".to_string()], now, &config)
                .unwrap()
                .unwrap();

            assert_eq!(
                actual,
                Local
                    .with_ymd_and_hms(2026, 9, expected_day, hour, 0, 0)
                    .unwrap()
            );
        }
    }

    #[test]
    fn 明示時刻と今日の組合せはlogical_dateを使う() {
        let now = Local.with_ymd_and_hms(2026, 8, 11, 2, 0, 0).unwrap();

        let actual = resolve_deadline_time(
            &["今日".to_string(), "14:30".to_string()],
            now,
            &SchronuConfig::default(),
        )
        .unwrap()
        .unwrap();

        assert_eq!(
            actual,
            Local.with_ymd_and_hms(2026, 8, 10, 14, 30, 0).unwrap()
        );
    }
}
