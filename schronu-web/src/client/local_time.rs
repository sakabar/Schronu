use chrono::{DateTime, FixedOffset, NaiveDate, Timelike, Utc};

pub(crate) const JAPAN_UTC_OFFSET_MINUTES: i32 = 9 * 60;

pub(crate) fn local_datetime(
    epoch_ms: i64,
    utc_offset_minutes: i32,
) -> Option<DateTime<FixedOffset>> {
    let offset_seconds = utc_offset_minutes.checked_mul(60)?;
    let offset = FixedOffset::east_opt(offset_seconds)?;
    Some(DateTime::<Utc>::from_timestamp_millis(epoch_ms)?.with_timezone(&offset))
}

pub(crate) fn jst_logical_date_with_start(
    epoch_ms: i64,
    start_of_day_minutes: u16,
) -> Option<NaiveDate> {
    logical_date_with_start(epoch_ms, start_of_day_minutes, &|_| {
        Some(JAPAN_UTC_OFFSET_MINUTES)
    })
}

pub(crate) fn logical_date_with_start(
    epoch_ms: i64,
    start_of_day_minutes: u16,
    offset_at: &impl Fn(i64) -> Option<i32>,
) -> Option<NaiveDate> {
    if start_of_day_minutes >= 1440 {
        return None;
    }
    let datetime = local_datetime(epoch_ms, offset_at(epoch_ms)?)?;
    let date = datetime.date_naive();
    if datetime.hour() * 60 + datetime.minute() < u32::from(start_of_day_minutes) {
        date.pred_opt()
    } else {
        Some(date)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_minute_boundary_assigns_every_instant_to_one_day() {
        for (minutes, clock) in [
            (0, "00:00:00"),
            (60, "01:00:00"),
            (90, "01:30:00"),
            (1439, "23:59:00"),
        ] {
            let boundary = DateTime::parse_from_rfc3339(&format!("2030-01-01T{clock}+09:00"))
                .unwrap()
                .timestamp_millis();
            let current = NaiveDate::from_ymd_opt(2030, 1, 1).unwrap();
            assert_eq!(
                jst_logical_date_with_start(boundary - 1, minutes),
                current.pred_opt()
            );
            assert_eq!(
                jst_logical_date_with_start(boundary, minutes),
                Some(current)
            );
        }
        assert_eq!(jst_logical_date_with_start(0, 1440), None);
    }
}
