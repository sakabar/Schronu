use chrono::{
    DateTime, Duration, Local, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, ParseError,
    TimeZone,
};
use std::fmt;

const LOGICAL_DATE_START_HOUR: u32 = 6;
pub const DEFAULT_START_OF_DAY_TIME: NaiveTime = NaiveTime::from_hms_opt(6, 0, 0).unwrap();
pub(crate) const DEFAULT_REPETITION_DEADLINE_TIME: NaiveTime =
    NaiveTime::from_hms_opt(LOGICAL_DATE_START_HOUR - 1, 59, 59).unwrap();
const DEADLINE_PENDING_BUFFER_MINUTES: i64 = 5;
const DEADLINE_FORCE_TODO_AFTER_START_BUFFER_MINUTES: i64 = 60;
pub const DEFAULT_END_OF_DAY_OFFSET_MINUTES: i64 = 30;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeadlineCalculationError {
    DurationOutOfRange {
        operation: &'static str,
        seconds: i64,
    },
    DateTimeOutOfRange {
        operation: &'static str,
        datetime: DateTime<Local>,
        seconds: i64,
    },
    DateTimeAdditionOutOfRange {
        operation: &'static str,
        datetime: DateTime<Local>,
        seconds: i64,
    },
}

impl DeadlineCalculationError {
    pub fn operation(&self) -> &'static str {
        match self {
            Self::DurationOutOfRange { operation, .. }
            | Self::DateTimeOutOfRange { operation, .. }
            | Self::DateTimeAdditionOutOfRange { operation, .. } => operation,
        }
    }

    pub fn reason(&self) -> &'static str {
        match self {
            Self::DurationOutOfRange { .. } => "duration is outside the supported range",
            Self::DateTimeOutOfRange { .. } => {
                "datetime subtraction is outside the supported range"
            }
            Self::DateTimeAdditionOutOfRange { .. } => {
                "datetime addition is outside the supported range"
            }
        }
    }
}

impl fmt::Display for DeadlineCalculationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DurationOutOfRange { operation, seconds } => write!(
                formatter,
                "{operation} duration is outside the supported range: seconds={seconds}"
            ),
            Self::DateTimeOutOfRange {
                operation,
                datetime,
                seconds,
            } => write!(
                formatter,
                "{operation} datetime subtraction is outside the supported range: datetime={datetime}, seconds={seconds}"
            ),
            Self::DateTimeAdditionOutOfRange {
                operation,
                datetime,
                seconds,
            } => write!(
                formatter,
                "{operation} datetime addition is outside the supported range: datetime={datetime}, seconds={seconds}"
            ),
        }
    }
}

impl std::error::Error for DeadlineCalculationError {}

pub(crate) fn try_appointment_duration(
    estimated_work_seconds: i64,
) -> Result<Duration, DeadlineCalculationError> {
    Duration::try_seconds(estimated_work_seconds).ok_or(
        DeadlineCalculationError::DurationOutOfRange {
            operation: "appointment_deadline",
            seconds: estimated_work_seconds,
        },
    )
}

pub(crate) fn try_appointment_deadline(
    appointment_start_time: DateTime<Local>,
    estimated_work_seconds: i64,
) -> Result<DateTime<Local>, DeadlineCalculationError> {
    let duration = try_appointment_duration(estimated_work_seconds)?;
    appointment_start_time.checked_add_signed(duration).ok_or(
        DeadlineCalculationError::DateTimeAdditionOutOfRange {
            operation: "appointment_deadline",
            datetime: appointment_start_time,
            seconds: estimated_work_seconds,
        },
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogicalDateTimePolicy {
    start_of_day_time: NaiveTime,
    end_of_day_offset_minutes: i64,
}

impl LogicalDateTimePolicy {
    pub fn new(end_of_day_offset_minutes: i64) -> Self {
        Self::with_start_of_day_time(DEFAULT_START_OF_DAY_TIME, end_of_day_offset_minutes)
    }

    pub fn with_start_of_day_time(
        start_of_day_time: NaiveTime,
        end_of_day_offset_minutes: i64,
    ) -> Self {
        Self {
            start_of_day_time,
            end_of_day_offset_minutes,
        }
    }

    pub fn start_of_day_time(self) -> NaiveTime {
        self.start_of_day_time
    }

    pub fn end_of_day_offset_minutes(self) -> i64 {
        self.end_of_day_offset_minutes
    }

    pub fn default_deadline_time(self) -> NaiveTime {
        self.start_of_day_time
            .overflowing_sub_signed(Duration::seconds(1))
            .0
    }

    pub fn logical_date(&self, datetime: DateTime<Local>) -> Option<NaiveDate> {
        self.logical_date_from_local_date_and_time(datetime.date_naive(), datetime.time())
    }

    fn logical_date_from_local_date_and_time(
        &self,
        date: NaiveDate,
        time: NaiveTime,
    ) -> Option<NaiveDate> {
        if time < self.start_of_day_time {
            date.pred_opt()
        } else {
            Some(date)
        }
    }

    pub fn next_logical_date_start(
        &self,
        datetime: DateTime<Local>,
    ) -> LocalResult<DateTime<Local>> {
        local_datetime(self.next_logical_date_start_naive(datetime))
    }

    pub fn logical_date_start(&self, date: NaiveDate) -> LocalResult<DateTime<Local>> {
        local_datetime(self.logical_date_start_naive(date))
    }

    pub fn logical_date_end(&self, date: NaiveDate) -> LocalResult<DateTime<Local>> {
        local_datetime(self.logical_date_end_naive(date))
    }

    pub fn deadline_pending_limit(
        &self,
        deadline: DateTime<Local>,
        estimated_work_seconds: i64,
    ) -> DateTime<Local> {
        deadline
            - Duration::seconds(estimated_work_seconds)
            - Duration::minutes(DEADLINE_PENDING_BUFFER_MINUTES)
    }

    pub fn try_deadline_pending_limit(
        &self,
        deadline: DateTime<Local>,
        estimated_work_seconds: i64,
    ) -> Result<DateTime<Local>, DeadlineCalculationError> {
        let duration = Duration::try_seconds(estimated_work_seconds).ok_or(
            DeadlineCalculationError::DurationOutOfRange {
                operation: "deadline_pending_limit",
                seconds: estimated_work_seconds,
            },
        )?;
        deadline
            .checked_sub_signed(duration)
            .and_then(|datetime| {
                datetime.checked_sub_signed(Duration::minutes(DEADLINE_PENDING_BUFFER_MINUTES))
            })
            .ok_or(DeadlineCalculationError::DateTimeOutOfRange {
                operation: "deadline_pending_limit",
                datetime: deadline,
                seconds: estimated_work_seconds,
            })
    }

    pub fn deadline_force_todo_after_start_threshold(
        &self,
        deadline: DateTime<Local>,
        remaining_work_seconds: i64,
    ) -> DateTime<Local> {
        deadline
            - Duration::seconds(remaining_work_seconds)
            - Duration::minutes(DEADLINE_FORCE_TODO_AFTER_START_BUFFER_MINUTES)
    }

    pub fn try_deadline_force_todo_after_start_threshold(
        &self,
        deadline: DateTime<Local>,
        remaining_work_seconds: i64,
    ) -> Result<DateTime<Local>, DeadlineCalculationError> {
        let duration = Duration::try_seconds(remaining_work_seconds).ok_or(
            DeadlineCalculationError::DurationOutOfRange {
                operation: "deadline_force_todo_after_start_threshold",
                seconds: remaining_work_seconds,
            },
        )?;
        deadline
            .checked_sub_signed(duration)
            .and_then(|datetime| {
                datetime.checked_sub_signed(Duration::minutes(
                    DEADLINE_FORCE_TODO_AFTER_START_BUFFER_MINUTES,
                ))
            })
            .ok_or(DeadlineCalculationError::DateTimeOutOfRange {
                operation: "deadline_force_todo_after_start_threshold",
                datetime: deadline,
                seconds: remaining_work_seconds,
            })
    }

    pub(crate) fn logical_date_and_time_naive(
        &self,
        date: NaiveDate,
        time: NaiveTime,
    ) -> Option<NaiveDateTime> {
        let date = if time < self.start_of_day_time {
            date.succ_opt()?
        } else {
            date
        };
        Some(date.and_time(time))
    }

    pub(crate) fn logical_date_start_naive(&self, date: NaiveDate) -> Option<NaiveDateTime> {
        Some(date.and_time(self.start_of_day_time))
    }

    pub(crate) fn next_logical_date_start_naive(
        &self,
        datetime: DateTime<Local>,
    ) -> Option<NaiveDateTime> {
        let date = if datetime.time() < self.start_of_day_time {
            Some(datetime.date_naive())
        } else {
            datetime.date_naive().succ_opt()
        };
        date.map(|date| date.and_time(self.start_of_day_time))
    }

    pub(crate) fn logical_date_end_naive(&self, date: NaiveDate) -> Option<NaiveDateTime> {
        let offset = Duration::try_minutes(self.end_of_day_offset_minutes);
        date.succ_opt()
            .and_then(|date| date.and_hms_opt(0, 0, 0))
            .zip(offset)
            .and_then(|(midnight, offset)| midnight.checked_add_signed(offset))
    }
}

fn local_datetime(naive: Option<NaiveDateTime>) -> LocalResult<DateTime<Local>> {
    match naive {
        Some(naive) => Local.from_local_datetime(&naive),
        None => LocalResult::None,
    }
}

pub fn parse_local_datetime(
    datetime_str: &str,
    format: &str,
) -> Result<LocalResult<DateTime<Local>>, ParseError> {
    NaiveDateTime::parse_from_str(datetime_str, format)
        .map(|datetime| datetime.and_local_timezone(Local))
}

#[test]
fn test_next_logical_date_start_6時以降の場合() {
    let dt = Local.with_ymd_and_hms(2023, 4, 1, 12, 0, 0).unwrap();
    let actual = LogicalDateTimePolicy::new(DEFAULT_END_OF_DAY_OFFSET_MINUTES)
        .next_logical_date_start(dt)
        .single()
        .unwrap();

    assert_eq!(actual, Local.with_ymd_and_hms(2023, 4, 2, 6, 0, 0).unwrap());
}

#[test]
fn test_next_logical_date_start_6時以前の場合() {
    let dt = Local.with_ymd_and_hms(2023, 4, 1, 1, 0, 0).unwrap();
    let actual = LogicalDateTimePolicy::new(DEFAULT_END_OF_DAY_OFFSET_MINUTES)
        .next_logical_date_start(dt)
        .single()
        .unwrap();

    assert_eq!(actual, Local.with_ymd_and_hms(2023, 4, 1, 6, 0, 0).unwrap());
}

#[cfg(test)]
mod logical_date_time_policy_contract_tests {
    use super::*;

    fn local_datetime(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(year, month, day, hour, minute, 0)
            .unwrap()
    }

    fn local_result_single(result: LocalResult<DateTime<Local>>) -> DateTime<Local> {
        match result {
            LocalResult::Single(datetime) => datetime,
            other => panic!("expected a single local datetime, got {other:?}"),
        }
    }

    #[test]
    fn logical_dateは06時境界で切り替わる() {
        let policy = LogicalDateTimePolicy::new(30);

        assert_eq!(
            policy.logical_date(local_datetime(2026, 8, 12, 5, 59)),
            chrono::NaiveDate::from_ymd_opt(2026, 8, 11)
        );
        assert_eq!(
            policy.logical_date(local_datetime(2026, 8, 12, 6, 0)),
            chrono::NaiveDate::from_ymd_opt(2026, 8, 12)
        );
        assert_eq!(
            policy.logical_date(local_datetime(2026, 8, 12, 6, 1)),
            chrono::NaiveDate::from_ymd_opt(2026, 8, 12)
        );
    }

    #[test]
    fn logical_dateは最小日の06時前をnoneにする() {
        let policy = LogicalDateTimePolicy::new(30);

        assert_eq!(
            policy.logical_date_from_local_date_and_time(
                chrono::NaiveDate::MIN,
                NaiveTime::from_hms_opt(5, 0, 0).unwrap()
            ),
            None
        );
    }

    #[test]
    fn next_logical_date_startは現在時刻より後の06時境界を返す() {
        let policy = LogicalDateTimePolicy::new(30);

        assert_eq!(
            local_result_single(policy.next_logical_date_start(local_datetime(2026, 8, 12, 5, 59))),
            local_datetime(2026, 8, 12, 6, 0)
        );
        assert_eq!(
            local_result_single(policy.next_logical_date_start(local_datetime(2026, 8, 12, 6, 0))),
            local_datetime(2026, 8, 13, 6, 0)
        );
        assert_eq!(
            local_result_single(policy.next_logical_date_start(local_datetime(2026, 8, 12, 6, 1))),
            local_datetime(2026, 8, 13, 6, 0)
        );
    }

    #[test]
    fn logical_date_startは対象日の06時を返す() {
        let policy = LogicalDateTimePolicy::new(30);
        let date = chrono::NaiveDate::from_ymd_opt(2026, 8, 12).unwrap();

        assert_eq!(
            local_result_single(policy.logical_date_start(date)),
            local_datetime(2026, 8, 12, 6, 0)
        );
    }

    #[test]
    fn logical_date_endは翌日00時へ正負のoffsetを適用する() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 8, 12).unwrap();

        assert_eq!(
            local_result_single(LogicalDateTimePolicy::new(30).logical_date_end(date)),
            local_datetime(2026, 8, 13, 0, 30)
        );
        assert_eq!(
            local_result_single(LogicalDateTimePolicy::new(120).logical_date_end(date)),
            local_datetime(2026, 8, 13, 2, 0)
        );
        assert_eq!(
            local_result_single(LogicalDateTimePolicy::new(-120).logical_date_end(date)),
            local_datetime(2026, 8, 12, 22, 0)
        );
    }

    #[test]
    fn logical_date_endは月と年を跨ぐ() {
        let policy = LogicalDateTimePolicy::new(30);
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();

        assert_eq!(
            local_result_single(policy.logical_date_end(date)),
            local_datetime(2027, 1, 1, 0, 30)
        );
    }

    #[test]
    fn deadline_pending_limitはdeadlineから見積時間と5分を引く() {
        let policy = LogicalDateTimePolicy::new(30);
        let deadline = local_datetime(2026, 8, 20, 12, 0);

        assert_eq!(
            policy.deadline_pending_limit(deadline, 30 * 60),
            local_datetime(2026, 8, 20, 11, 25)
        );
    }

    #[test]
    fn checked_deadline計算は通常値と巨大な受理可能秒数を保持する() {
        let policy = LogicalDateTimePolicy::new(30);
        let deadline = local_datetime(200_000, 1, 1, 0, 0);

        assert_eq!(
            policy
                .try_deadline_pending_limit(deadline, 30 * 60)
                .unwrap(),
            deadline - Duration::minutes(35)
        );
        assert_eq!(
            policy
                .try_deadline_pending_limit(deadline, 1_000_000_000_000)
                .unwrap(),
            deadline - Duration::seconds(1_000_000_000_000) - Duration::minutes(5)
        );
    }

    #[test]
    fn checked_deadline計算はduration範囲外を演算名付きerrorにする() {
        let policy = LogicalDateTimePolicy::new(30);
        let deadline = local_datetime(2026, 8, 20, 12, 0);

        assert_eq!(
            policy.try_deadline_pending_limit(deadline, i64::MAX),
            Err(DeadlineCalculationError::DurationOutOfRange {
                operation: "deadline_pending_limit",
                seconds: i64::MAX,
            })
        );
    }

    #[test]
    fn checked_deadline計算はchrono_durationの最大受理秒数と直後を区別する() {
        let policy = LogicalDateTimePolicy::new(30);
        let deadline: DateTime<Local> = DateTime::<Local>::MAX_UTC.into();
        let maximum_duration_seconds = i64::MAX / 1_000;

        assert!(matches!(
            policy.try_deadline_pending_limit(deadline, maximum_duration_seconds),
            Err(DeadlineCalculationError::DateTimeOutOfRange { .. })
        ));
        assert_eq!(
            policy.try_deadline_pending_limit(deadline, maximum_duration_seconds + 1),
            Err(DeadlineCalculationError::DurationOutOfRange {
                operation: "deadline_pending_limit",
                seconds: maximum_duration_seconds + 1,
            })
        );
    }

    #[test]
    fn checked_deadline計算はduration範囲内の日時下限超過を別errorにする() {
        let policy = LogicalDateTimePolicy::new(30);
        let deadline: DateTime<Local> = DateTime::<Local>::MIN_UTC.into();

        assert_eq!(
            policy.try_deadline_pending_limit(deadline, 0),
            Err(DeadlineCalculationError::DateTimeOutOfRange {
                operation: "deadline_pending_limit",
                datetime: deadline,
                seconds: 0,
            })
        );

        let upper: DateTime<Local> = DateTime::<Local>::MAX_UTC.into();
        assert_eq!(
            policy.try_deadline_pending_limit(upper, 0).unwrap(),
            upper - Duration::minutes(5)
        );
    }

    #[test]
    fn deadline_force_todo_after_start_thresholdはdeadlineから残作業時間と60分を引く() {
        let policy = LogicalDateTimePolicy::new(30);
        let deadline = local_datetime(2026, 8, 20, 12, 0);

        assert_eq!(
            policy.deadline_force_todo_after_start_threshold(deadline, 30 * 60),
            local_datetime(2026, 8, 20, 10, 30)
        );
        assert_eq!(
            policy.deadline_force_todo_after_start_threshold(deadline, 0),
            local_datetime(2026, 8, 20, 11, 0)
        );
    }
}

#[cfg(test)]
mod configured_day_start_tests {
    use super::*;

    #[test]
    fn 分精度の開始境界ちょうどで論理日と時刻変換と次開始を切り替える() {
        let boundary = NaiveTime::from_hms_opt(1, 30, 0).unwrap();
        let policy = LogicalDateTimePolicy::with_start_of_day_time(boundary, -360);
        let date = NaiveDate::from_ymd_opt(2030, 1, 10).unwrap();
        let before = Local
            .from_local_datetime(&date.and_hms_opt(1, 29, 59).unwrap())
            .single()
            .unwrap();
        let exact = Local
            .from_local_datetime(&date.and_time(boundary))
            .single()
            .unwrap();
        assert_eq!(policy.logical_date(before), date.pred_opt());
        assert_eq!(policy.logical_date(exact), Some(date));
        assert_eq!(policy.next_logical_date_start(before).single(), Some(exact));
        assert_eq!(
            policy
                .next_logical_date_start(exact)
                .single()
                .unwrap()
                .date_naive(),
            date.succ_opt().unwrap()
        );
        assert_eq!(
            policy
                .logical_date_and_time_naive(date, NaiveTime::from_hms_opt(1, 29, 59).unwrap())
                .unwrap()
                .date(),
            date.succ_opt().unwrap()
        );
        assert_eq!(
            policy
                .logical_date_and_time_naive(date, boundary)
                .unwrap()
                .date(),
            date
        );
        assert_eq!(
            policy.logical_date_end(date).single().unwrap().time(),
            NaiveTime::from_hms_opt(18, 0, 0).unwrap()
        );
    }

    #[test]
    fn 深夜零時開始は同じ暦日へ分類し省略締切は23時59分59秒になる() {
        let policy = LogicalDateTimePolicy::with_start_of_day_time(NaiveTime::MIN, 0);
        let date = NaiveDate::from_ymd_opt(2030, 1, 10).unwrap();
        let exact = Local
            .from_local_datetime(&date.and_time(NaiveTime::MIN))
            .single()
            .unwrap();
        assert_eq!(policy.logical_date(exact), Some(date));
        assert_eq!(
            policy.logical_date_end(date).single().unwrap().date_naive(),
            date.succ_opt().unwrap()
        );
        assert_eq!(
            policy.default_deadline_time(),
            NaiveTime::from_hms_opt(23, 59, 59).unwrap()
        );
    }
}
