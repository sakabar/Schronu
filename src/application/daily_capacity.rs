use super::interface::FreeTimeManagerTrait;
use super::task_use_case::{resolve_local_datetime, ApplicationError};
use crate::entity::datetime::{LogicalDateTimePolicy, DEFAULT_END_OF_DAY_OFFSET_MINUTES};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike};

pub const RHO_GOAL: f64 = 0.7;
pub const END_OF_DAY_OFFSET_MINUTES: i64 = DEFAULT_END_OF_DAY_OFFSET_MINUTES;
pub const BAND_SECONDS_PER_DAY: i64 = 24 * 60 * 60;
const DAYS_PER_WEEK: u8 = 7;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DailyBandDurations {
    pub unavailable_seconds: i64,
    pub elapsed_seconds: i64,
    pub repetitive_seconds: i64,
    pub non_repetitive_seconds: i64,
    pub rho_leeway_seconds: i64,
}

pub fn calculate_daily_band_durations(
    is_today: bool,
    full_day_free_minutes: i64,
    remaining_free_minutes: i64,
    total_work_seconds: i64,
    repetitive_work_seconds: i64,
    diff_to_goal_hours: f64,
) -> DailyBandDurations {
    DailyBandDurations {
        unavailable_seconds: (BAND_SECONDS_PER_DAY - full_day_free_minutes.max(0) * 60).max(0),
        elapsed_seconds: if is_today {
            (full_day_free_minutes - remaining_free_minutes).max(0) * 60
        } else {
            0
        },
        repetitive_seconds: repetitive_work_seconds.max(0),
        non_repetitive_seconds: (total_work_seconds - repetitive_work_seconds).max(0),
        rho_leeway_seconds: (-diff_to_goal_hours * 3600.0).max(0.0).round() as i64,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DailyLoadDayInput {
    pub free_time_minutes: i64,
    pub total_work_seconds: i64,
    pub repetitive_work_seconds: i64,
    pub adjustable_work_seconds: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DailyLoadCumulative {
    pub accumulated_rho_diff_seconds: i64,
    pub accumulated_free_diff_seconds: i64,
    pub accumulated_rho_ratio: f64,
}

#[derive(Default)]
pub struct DailyLoadAccumulator {
    accumulated_rho_diff: chrono::Duration,
    accumulated_free_diff: chrono::Duration,
    accumulated_rho_ratio: f64,
}

impl DailyLoadAccumulator {
    pub(crate) fn current(&self) -> DailyLoadCumulative {
        DailyLoadCumulative {
            accumulated_rho_diff_seconds: self.accumulated_rho_diff.num_seconds(),
            accumulated_free_diff_seconds: self.accumulated_free_diff.num_seconds(),
            accumulated_rho_ratio: self.accumulated_rho_ratio,
        }
    }

    pub fn advance(&mut self, input: DailyLoadDayInput) -> DailyLoadCumulative {
        let adjustable = chrono::Duration::seconds(input.adjustable_work_seconds.max(0));
        if self.accumulated_free_diff < -adjustable {
            self.accumulated_free_diff = -adjustable;
        }

        let free_time_hours = input.free_time_minutes as f64 / 60.0;
        let total_work_hours = input.total_work_seconds as f64 / 3600.0;
        let repetitive_work_hours = input.repetitive_work_seconds as f64 / 3600.0;
        let daily_free_diff_minutes = ((total_work_hours - free_time_hours) * 60.0) as i64;
        self.accumulated_free_diff += chrono::Duration::minutes(daily_free_diff_minutes);

        let non_repetitive_free_hours = free_time_hours - repetitive_work_hours;
        let [_, non_repetitive_rho] = schronu_shared::rho::load_ratios(
            i128::from(input.total_work_seconds) - i128::from(input.repetitive_work_seconds),
            i128::from(input.repetitive_work_seconds),
            i128::from(input.free_time_minutes) * 60,
        );
        let accumulated_rho_ratio = if non_repetitive_free_hours > 0.0 {
            self.accumulated_free_diff.num_minutes() as f64 / 60.0 / non_repetitive_free_hours
        } else {
            f64::INFINITY
        };
        self.accumulated_rho_ratio = accumulated_rho_ratio;
        let diff_to_goal = calculate_daily_rho_diff_hours(
            input.free_time_minutes,
            input.repetitive_work_seconds,
            input.total_work_seconds,
        );
        let diff_to_goal_minutes = (diff_to_goal.abs() * 60.0) as i64;

        self.accumulated_rho_diff = if accumulated_rho_ratio >= 0.0 {
            self.accumulated_free_diff
        } else if accumulated_rho_ratio < RHO_GOAL - 1.0 && non_repetitive_rho < RHO_GOAL {
            self.accumulated_rho_diff - chrono::Duration::minutes(diff_to_goal_minutes)
        } else if accumulated_rho_ratio < 0.0 {
            chrono::Duration::zero()
        } else {
            self.accumulated_rho_diff
        };

        DailyLoadCumulative {
            accumulated_rho_diff_seconds: self.accumulated_rho_diff.num_seconds(),
            accumulated_free_diff_seconds: self.accumulated_free_diff.num_seconds(),
            accumulated_rho_ratio,
        }
    }
}

pub fn calculate_daily_leeway_seconds(
    free_time_minutes: i64,
    repetitive_work_seconds: i64,
    total_work_seconds: i64,
) -> i64 {
    (-calculate_daily_rho_diff_hours(
        free_time_minutes,
        repetitive_work_seconds,
        total_work_seconds,
    ) * 3600.0)
        .floor()
        .max(0.0) as i64
}
pub fn calculate_daily_rho_diff_hours(
    free_time_minutes: i64,
    repetitive_work_seconds: i64,
    total_work_seconds: i64,
) -> f64 {
    let non_repetitive_free_seconds = free_time_minutes * 60 - repetitive_work_seconds;
    let non_repetitive_work_seconds = total_work_seconds - repetitive_work_seconds;

    if non_repetitive_free_seconds <= 0 {
        return 0.0;
    }

    (non_repetitive_work_seconds as f64 - non_repetitive_free_seconds as f64 * RHO_GOAL) / 3600.0
}

pub fn calculate_free_time_minutes_for_logical_date(
    date: &NaiveDate,
    last_synced_time: DateTime<Local>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
) -> Result<i64, ApplicationError> {
    calculate_free_time_minutes_for_logical_date_with_end_of_day_offset_minutes(
        date,
        last_synced_time,
        free_time_manager,
        END_OF_DAY_OFFSET_MINUTES,
    )
}

pub fn calculate_free_time_minutes_for_logical_date_with_end_of_day_offset_minutes(
    date: &NaiveDate,
    last_synced_time: DateTime<Local>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<i64, ApplicationError> {
    let policy = free_time_manager.logical_date_time_policy();
    let current_logical_date = policy.try_logical_date(last_synced_time)?;
    if *date != current_logical_date {
        return calculate_full_day_free_time_minutes_for_logical_date_with_end_of_day_offset_minutes(
            date,
            free_time_manager,
            end_of_day_offset_minutes,
        );
    }

    let eod = policy.try_logical_date_end(*date, end_of_day_offset_minutes)?;
    if last_synced_time < eod {
        Ok(free_time_manager.get_free_minutes(&last_synced_time, &eod))
    } else {
        Ok(0)
    }
}

pub fn calculate_full_day_free_time_minutes_for_logical_date(
    date: &NaiveDate,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
) -> Result<i64, ApplicationError> {
    calculate_full_day_free_time_minutes_for_logical_date_with_end_of_day_offset_minutes(
        date,
        free_time_manager,
        END_OF_DAY_OFFSET_MINUTES,
    )
}

pub fn calculate_full_day_free_time_minutes_for_logical_date_with_end_of_day_offset_minutes(
    date: &NaiveDate,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<i64, ApplicationError> {
    let policy = free_time_manager.logical_date_time_policy();
    let start = policy.try_logical_date_start(*date)?;
    let end = policy.try_logical_date_end(*date, end_of_day_offset_minutes)?;
    Ok(free_time_manager.get_free_minutes(&start, &end))
}

pub fn try_logical_date(datetime: DateTime<Local>) -> Result<NaiveDate, ApplicationError> {
    LogicalDateTimePolicy::new(END_OF_DAY_OFFSET_MINUTES).try_logical_date(datetime)
}

pub fn try_local_date_and_time(
    date: NaiveDate,
    time: NaiveTime,
) -> Result<DateTime<Local>, ApplicationError> {
    LogicalDateTimePolicy::new(END_OF_DAY_OFFSET_MINUTES).try_local_date_and_time(date, time)
}

pub fn try_next_logical_date_start(
    datetime: DateTime<Local>,
) -> Result<DateTime<Local>, ApplicationError> {
    LogicalDateTimePolicy::new(END_OF_DAY_OFFSET_MINUTES).try_next_logical_date_start(datetime)
}

pub fn try_logical_date_start(date: NaiveDate) -> Result<DateTime<Local>, ApplicationError> {
    LogicalDateTimePolicy::new(END_OF_DAY_OFFSET_MINUTES).try_logical_date_start(date)
}

pub fn try_logical_date_end(
    date: NaiveDate,
    end_of_day_offset_minutes: i64,
) -> Result<DateTime<Local>, ApplicationError> {
    LogicalDateTimePolicy::new(END_OF_DAY_OFFSET_MINUTES)
        .try_logical_date_end(date, end_of_day_offset_minutes)
}

pub trait LogicalDateTimePolicyExt {
    fn try_logical_date(&self, datetime: DateTime<Local>) -> Result<NaiveDate, ApplicationError>;
    fn try_local_date_and_time(
        &self,
        date: NaiveDate,
        time: NaiveTime,
    ) -> Result<DateTime<Local>, ApplicationError>;
    fn try_logical_date_and_time(
        &self,
        date: NaiveDate,
        time: NaiveTime,
        operation: &'static str,
        reference: DateTime<Local>,
    ) -> Result<DateTime<Local>, ApplicationError>;
    fn try_next_logical_date_start(
        &self,
        datetime: DateTime<Local>,
    ) -> Result<DateTime<Local>, ApplicationError>;
    fn try_logical_date_start(&self, date: NaiveDate) -> Result<DateTime<Local>, ApplicationError>;
    fn try_logical_date_end(
        &self,
        date: NaiveDate,
        end_of_day_offset_minutes: i64,
    ) -> Result<DateTime<Local>, ApplicationError>;
}

impl LogicalDateTimePolicyExt for LogicalDateTimePolicy {
    fn try_logical_date(&self, datetime: DateTime<Local>) -> Result<NaiveDate, ApplicationError> {
        (*self)
            .logical_date(datetime)
            .ok_or(ApplicationError::LogicalDateOutOfRange {
                operation: "logical_date",
                datetime,
            })
    }

    fn try_local_date_and_time(
        &self,
        date: NaiveDate,
        time: NaiveTime,
    ) -> Result<DateTime<Local>, ApplicationError> {
        let local_datetime = date.and_time(time);
        resolve_local_datetime(local_datetime, Local.from_local_datetime(&local_datetime))
    }

    fn try_logical_date_and_time(
        &self,
        date: NaiveDate,
        time: NaiveTime,
        operation: &'static str,
        reference: DateTime<Local>,
    ) -> Result<DateTime<Local>, ApplicationError> {
        let local_datetime = (*self).logical_date_and_time_naive(date, time).ok_or(
            ApplicationError::LogicalDateOutOfRange {
                operation,
                datetime: reference,
            },
        )?;
        resolve_local_datetime(local_datetime, Local.from_local_datetime(&local_datetime))
    }

    fn try_next_logical_date_start(
        &self,
        datetime: DateTime<Local>,
    ) -> Result<DateTime<Local>, ApplicationError> {
        let policy = *self;
        let naive = policy.next_logical_date_start_naive(datetime).ok_or(
            ApplicationError::LogicalDateOutOfRange {
                operation: "next_logical_date_start",
                datetime,
            },
        )?;
        resolve_local_datetime(naive, policy.next_logical_date_start(datetime))
    }

    fn try_logical_date_start(&self, date: NaiveDate) -> Result<DateTime<Local>, ApplicationError> {
        let policy = *self;
        let naive = policy
            .logical_date_start_naive(date)
            .ok_or(ApplicationError::LogicalDateStartOutOfRange { date })?;
        resolve_local_datetime(naive, policy.logical_date_start(date))
    }

    fn try_logical_date_end(
        &self,
        date: NaiveDate,
        end_of_day_offset_minutes: i64,
    ) -> Result<DateTime<Local>, ApplicationError> {
        let policy = LogicalDateTimePolicy::with_start_of_day_time(
            self.start_of_day_time(),
            end_of_day_offset_minutes,
        );
        let naive = policy.logical_date_end_naive(date).ok_or(
            ApplicationError::LogicalDateEndOutOfRange {
                date,
                end_of_day_offset_minutes,
            },
        )?;
        resolve_local_datetime(naive, policy.logical_date_end(date))
    }
}

pub(crate) fn find_defer_time_on_date(
    date: NaiveDate,
    now: DateTime<Local>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    let policy = free_time_manager.logical_date_time_policy();
    let day_start = policy.try_logical_date_start(date)?;
    if date < policy.try_logical_date(now)? {
        // Past dates skip availability and use one second after the configured day start.
        return day_start
            .checked_add_signed(Duration::seconds(1))
            .map(Some)
            .ok_or(ApplicationError::LogicalDateOutOfRange {
                operation: "defer_date",
                datetime: day_start,
            });
    }
    find_first_defer_time(
        day_start.max(now),
        free_time_manager,
        end_of_day_offset_minutes,
    )
}

pub(crate) fn find_first_defer_time(
    start_from: DateTime<Local>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    let policy = free_time_manager.logical_date_time_policy();
    find_first_defer_time_from_date(
        policy.try_logical_date(start_from)?,
        start_from,
        free_time_manager,
        end_of_day_offset_minutes,
    )
}

pub(crate) fn find_first_defer_time_from_date(
    first_date: NaiveDate,
    start_from: DateTime<Local>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    end_of_day_offset_minutes: i64,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    let policy = free_time_manager.logical_date_time_policy();
    let mut start = policy.try_logical_date_start(first_date)?;
    let first_minute = defer_minute_start(start_from, "defer_search_start")?;

    for _ in 0..DAYS_PER_WEEK {
        let next_start = policy.try_next_logical_date_start(start)?;
        let end = policy
            .try_logical_date_end(start.date_naive(), end_of_day_offset_minutes)?
            .min(next_start);
        if let Some(available_at) =
            free_time_manager.first_free_minute(start.max(first_minute), end)
        {
            return Ok(Some(available_at.max(start_from)));
        }
        start = next_start;
    }
    Ok(None)
}

pub(crate) fn find_first_free_defer_time_through(
    start_from: DateTime<Local>,
    deadline_limit: DateTime<Local>,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
) -> Result<Option<DateTime<Local>>, ApplicationError> {
    if start_from > deadline_limit {
        return Ok(None);
    }
    let start = defer_minute_start(start_from, "defer_search_start")?;
    let end = defer_minute_start(deadline_limit, "defer_search_end")?
        .checked_add_signed(Duration::minutes(1))
        .ok_or(ApplicationError::LogicalDateOutOfRange {
            operation: "defer_search_end",
            datetime: deadline_limit,
        })?;
    Ok(free_time_manager
        .first_free_minute(start, end)
        .map(|available_at| available_at.max(start_from)))
}

fn defer_minute_start(
    datetime: DateTime<Local>,
    operation: &'static str,
) -> Result<DateTime<Local>, ApplicationError> {
    let elapsed = Duration::seconds(i64::from(datetime.second()))
        + Duration::nanoseconds(i64::from(datetime.nanosecond()));
    datetime
        .checked_sub_signed(elapsed)
        .ok_or(ApplicationError::LogicalDateOutOfRange {
            operation,
            datetime,
        })
}

#[cfg(test)]
#[path = "daily_capacity_tests.rs"]
mod tests;
