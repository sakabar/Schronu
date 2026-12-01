use crate::client::rho_activity::{RhoActivity, WorkInterval};
use schronu_shared::rho::RhoHistory;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Mark {
    Zero,
    One,
    Trough,
}

pub(super) const CROSSINGS: [(Mark, f64); 2] = [(Mark::Zero, 0.0), (Mark::One, 1.0)];
const MIN_IDLE_SECONDS: i64 = 180;
const SHORT_ESTIMATE_GRACE_SECONDS: i64 = 60;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Source {
    Overall,
    Single,
    Both,
}

pub(super) type AxisMarks = BTreeMap<(i64, Mark), Source>;

#[derive(Default)]
pub(super) struct MarkCollector {
    previous: [Option<(i64, f64)>; 2],
    pub(super) marks: AxisMarks,
}

impl MarkCollector {
    pub(super) fn observe(&mut self, elapsed: i64, visible_ratios: [f64; 2], first_in_path: bool) {
        for ((previous, ratio), source) in self
            .previous
            .iter_mut()
            .zip(visible_ratios)
            .zip([Source::Overall, Source::Single])
        {
            let point = (elapsed, ratio);
            let Some((time, from)) = previous.replace(point) else {
                continue;
            };
            if first_in_path || from == ratio {
                continue;
            }
            let mut record = |minute, mark| {
                self.marks
                    .entry((minute, mark))
                    .and_modify(|prior| {
                        if *prior != source {
                            *prior = Source::Both;
                        }
                    })
                    .or_insert(source);
            };
            for (mark, level) in CROSSINGS {
                if mark == Mark::One && (from >= level || ratio < level) {
                    continue;
                }
                let fraction = (level - from) / (ratio - from);
                if (0.0..=1.0).contains(&fraction) {
                    let seconds = time as f64 + fraction * (elapsed - time) as f64;
                    record((seconds / 60.).floor() as i64, mark);
                }
            }
        }
    }
}

pub(super) fn record_troughs(report: &RhoHistory, activity: &RhoActivity, marks: &mut AxisMarks) {
    let completed = report.completed.iter().map(|task| WorkInterval {
        start: task.end.saturating_sub(task.actual),
        end: task.end,
        estimate: Some(task.estimate),
    });
    let sessions = activity.sessions.iter().map(|(session, end)| WorkInterval {
        start: session.started_at_epoch_ms.div_euclid(1000),
        end: *end,
        estimate: Some(session.estimated_work_seconds_at_start),
    });
    let mut intervals: Vec<_> = completed
        .chain(activity.recorded.iter().copied())
        .chain(sessions)
        .filter(|work| {
            work.end >= work.start && work.end >= report.start && work.start <= report.end
        })
        .collect();
    intervals.sort_unstable_by_key(|work| work.start);
    let mut record = |time| {
        marks.insert(((time - report.start) / 60, Mark::Trough), Source::Both);
    };
    let mut last_end: Option<i64> = None;
    for work in intervals {
        let actual = work.end.saturating_sub(work.start);
        if work.start >= report.start
            && work.estimate.is_some_and(|estimate| {
                matches!(estimate, 0 | 1) && actual - estimate > SHORT_ESTIMATE_GRACE_SECONDS
            })
        {
            record(work.start);
        }
        if let Some(left) = last_end {
            let mut cursor = left;
            let mut available_from = left;
            while cursor < work.start {
                let minute = (cursor - report.start) / 60;
                let next = (report.start + (minute + 1) * 60).min(work.start);
                if !report
                    .free_minutes
                    .get(minute as usize)
                    .copied()
                    .unwrap_or(false)
                {
                    if cursor - available_from >= MIN_IDLE_SECONDS {
                        record(available_from);
                    }
                    available_from = next;
                }
                cursor = next;
            }
            if cursor - available_from >= MIN_IDLE_SECONDS {
                record(available_from);
            }
        }
        last_end = Some(last_end.unwrap_or(report.start).max(work.end));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 一の印は下から達した系列だけを表示分ごとにまとめる() {
        let mut collector = MarkCollector::default();
        for (t, pair) in [
            (0, [0.98, 1.02]),
            (60, [1.0, 1.0]),
            (120, [1.0, 0.98]),
            (180, [1.02, 0.98]),
            (240, [0.98, 0.98]),
            (270, [0.98, 1.02]),
            (300, [0.98, 0.98]),
            (360, [1.0, 1.0]),
        ] {
            collector.observe(t, pair, t == 0);
        }
        assert_eq!(
            collector.marks,
            AxisMarks::from([
                ((1, Mark::One), Source::Overall),
                ((4, Mark::One), Source::Single),
                ((6, Mark::One), Source::Both),
            ])
        );
    }
}
