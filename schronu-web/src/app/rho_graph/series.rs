mod forecast;
use super::axis::{record_troughs, AxisMarks, MarkCollector, CROSSINGS};
use super::measured::{measured_tasks, MeasuredTask};
use crate::client::rho_activity::RhoActivity;
use forecast::Forecast;
use schronu_shared::rho::{RhoCompletion, RhoHistory, RhoTaskPlan};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

pub(super) const MAX_RATIO: f64 = 1.1;

pub(super) fn plot_y(ratio: f64) -> f64 {
    130. - 116. * (ratio.min(MAX_RATIO) / MAX_RATIO)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Point {
    pub time: i64,
    pub one: i128,
    pub repeat: i128,
    pub available: i64,
}

impl Point {
    fn interpolate(self, right: &Self, time: i64) -> Self {
        let elapsed = i128::from(time - self.time);
        let duration = i128::from(right.time - self.time);
        let interpolate = |a, b| a + (b - a) * elapsed / duration;
        Point {
            time,
            one: interpolate(self.one, right.one),
            repeat: interpolate(self.repeat, right.repeat),
            available: interpolate(self.available.into(), right.available.into()) as i64,
        }
    }

    pub fn ratios(self) -> [f64; 2] {
        schronu_shared::rho::load_ratios(self.one, self.repeat, i128::from(self.available))
    }
}

// A completion can release an unused estimate immediately. Between events the
// work decreases at one second per active task, independently for each class.
#[derive(Default)]
struct Change {
    slope_delta: [i128; 2],
    released: [i128; 2],
}

#[derive(PartialEq)]
pub(super) struct Series {
    pub(super) points: Vec<Point>,
    pub paths: [String; 2],
    pub forecast_paths: [String; 2],
    pub marks: AxisMarks,
    pub forecast_from: Option<i64>,
    forecast: Option<Forecast>,
    pub start: i64,
    pub end: i64,
    pub cutoff: i64,
    pub future: bool,
}

fn add_work(
    changes: &mut BTreeMap<i64, Change>,
    active: &mut [i128; 2],
    range: std::ops::RangeInclusive<i64>,
    began: i64,
    stop: i64,
    class: usize,
) {
    let (start, cutoff) = range.into_inner();
    if began <= start && start < stop {
        active[class] += 1;
    }
    if began < stop {
        for (time, delta) in [(began, 1), (stop, -1)] {
            if start < time && time <= cutoff {
                changes.entry(time).or_default().slope_delta[class] += delta;
            }
        }
    }
}

fn completed_work_remaining(task: &RhoCompletion, time: i64) -> i64 {
    if time >= task.end {
        return 0;
    }
    let began = task.end.saturating_sub(task.actual);
    let elapsed = time.saturating_sub(began).max(0);
    task.estimate.saturating_sub(elapsed).max(0)
}

fn remaining_capacity(elapsed: i64, free: &[i64]) -> i64 {
    let minute = (elapsed / 60) as usize;
    let Some((&current, &later)) = free.get(minute).zip(free.get(minute + 1)) else {
        return 0;
    };
    // The suffix drops by one only when the current minute is available.
    60 * later + (60 - elapsed % 60) * (current - later)
}

fn refine_plot_interval(
    left: Point,
    right: Point,
    sample: &impl Fn(Point) -> Point,
    emit: &mut impl FnMut(Point),
) {
    let duration = right.time - left.time;
    if duration <= 1 {
        return;
    }
    let middle = sample(left.interpolate(&right, left.time + duration / 2));
    let [from, mid, to] = [left, middle, right].map(Point::ratios);
    let fraction = (middle.time - left.time) as f64 / duration as f64;
    let needs_detail = (0..from.len()).any(|series| {
        let (from, mid, to) = (from[series], mid[series], to[series]);
        let left_y = plot_y(from);
        let chord_y = left_y + (plot_y(to) - left_y) * fraction;
        let crosses_cap = (from >= MAX_RATIO) != (to >= MAX_RATIO);
        let misses_crossing = CROSSINGS.iter().any(|&(_, level)| {
            (from < level && to < level && mid >= level)
                || (from > level && to > level && mid <= level)
        });
        crosses_cap || misses_crossing || (plot_y(mid) - chord_y).abs() > 0.2
    });
    // Subdivide where the chord differs visibly from either load, keeping the
    // search for the display cap and threshold crossings on the same path.
    if needs_detail {
        refine_plot_interval(left, middle, sample, emit);
        emit(middle);
        refine_plot_interval(middle, right, sample, emit);
    }
}

impl Series {
    pub fn build(
        report: &RhoHistory,
        completions: &[(i64, RhoTaskPlan)],
        activity: &RhoActivity,
    ) -> Self {
        Self::build_with_mode(report, completions, activity, false)
    }

    pub fn build_offline(
        report: &RhoHistory,
        completions: &[(i64, RhoTaskPlan)],
        activity: &RhoActivity,
    ) -> Self {
        Self::build_with_mode(report, completions, activity, true)
    }

    fn build_with_mode(
        report: &RhoHistory,
        completions: &[(i64, RhoTaskPlan)],
        activity: &RhoActivity,
        offline: bool,
    ) -> Self {
        let start = report.start;
        let end = report.end;
        let measured = measured_tasks(report, activity);
        let saved_future = report.observed < start && !report.today;
        let future = saved_future && measured.is_empty();
        let observed = if saved_future {
            start
        } else if report.today {
            report.observed.clamp(start, end)
        } else {
            end
        };
        let cutoff = measured
            .iter()
            .map(|task| task.end)
            .fold(observed, i64::max);
        let mut changes: BTreeMap<i64, Change> = BTreeMap::new();
        changes.entry(cutoff).or_default();
        for minute in (start..=cutoff).step_by(60) {
            changes.entry(minute).or_default();
        }
        let mut remaining = [i128::from(report.one), i128::from(report.repeat)];
        let mut active = [0_i128; 2];
        for task in &measured {
            let class = usize::from(task.plan.repetitive);
            remaining[class] -= i128::from((start.min(task.budget_end) - task.start).max(0));
            add_work(
                &mut changes,
                &mut active,
                start..=cutoff,
                task.start,
                task.budget_end,
                class,
            );
        }
        for task in report
            .completed
            .iter()
            .filter(|row| !future && row.end > start)
        {
            let class = usize::from(task.repetitive);
            let began = task.end.saturating_sub(task.actual);
            let stop = task.end.min(began.saturating_add(task.estimate));
            remaining[class] += i128::from(completed_work_remaining(task, start));
            add_work(
                &mut changes,
                &mut active,
                start..=cutoff,
                began,
                stop,
                class,
            );
            if task.end <= cutoff {
                changes.entry(task.end).or_default().released[class] +=
                    i128::from(task.estimate.saturating_sub(task.actual).max(0));
            }
        }
        if !measured.is_empty() {
            // Device completions before the new forecast boundary belong to the actual path.
            for (end_time, task) in completions.iter().filter(|(time, _)| *time <= cutoff) {
                changes.entry((*end_time).max(start)).or_default().released
                    [usize::from(task.repetitive)] += i128::from(task.work);
            }
        }
        // Each suffix counts the free minute slots from that clock minute to day-end.
        let mut free = vec![0_i64; report.free_minutes.len() + 1];
        for i in (0..report.free_minutes.len()).rev() {
            free[i] = free[i + 1] + i64::from(report.free_minutes[i]);
        }
        let mut points = Vec::new();
        let mut previous = start;
        for (time, change) in changes {
            let elapsed = i128::from(time - previous);
            for i in 0..2 {
                remaining[i] -= active[i] * elapsed;
                active[i] += change.slope_delta[i];
            }
            let available = remaining_capacity(time - start, &free);
            if change.released != [0, 0] {
                points.push(Point {
                    time,
                    one: remaining[0],
                    repeat: remaining[1],
                    available,
                });
                remaining[0] -= change.released[0];
                remaining[1] -= change.released[1];
            }
            points.push(Point {
                time,
                one: remaining[0],
                repeat: remaining[1],
                available,
            });
            previous = time;
        }
        let history_length = points.len();
        let forecast_from = (report.today || saved_future)
            .then_some(cutoff)
            .filter(|time| *time < end);
        let forecast = (report.today || saved_future).then(|| {
            let initial = *points.last().unwrap();
            offline
                .then(|| forecast::reschedule(report, initial, activity, &measured))
                .flatten()
                .unwrap_or_else(|| Forecast::new(initial, &report.forecast, completions, &measured))
        });
        if let Some(model) = &forecast {
            let mut times = BTreeSet::from([cutoff, end]);
            times.extend((start..=end).step_by(60).filter(|&time| cutoff < time));
            model.extend_times(&mut times, cutoff, end);
            for time in times {
                let available = remaining_capacity(time - start, &free);
                let point = model.at(time, available);
                if let Some(released) = model.released_at(time) {
                    points.push(Point {
                        one: point.one + released[0],
                        repeat: point.repeat + released[1],
                        ..point
                    });
                }
                points.push(point);
            }
        }
        let mut result = Self {
            points,
            forecast,
            forecast_from,
            forecast_paths: Default::default(),
            marks: Default::default(),
            paths: Default::default(),
            start,
            end,
            cutoff,
            future,
        };
        let mut collector = MarkCollector::default();
        if !future {
            result.paths =
                result.plot_paths(&result.points[..history_length], None, &mut collector);
        }
        if result.forecast_from.is_some() {
            result.forecast_paths = result.plot_paths(
                &result.points[history_length..],
                result.forecast.as_ref(),
                &mut collector,
            );
        }
        record_troughs(report, activity, &mut collector.marks);
        result.marks = collector.marks;
        result
    }

    pub fn predicted_at(&self, time: i64) -> bool {
        self.future
            || self.forecast.as_ref().is_some_and(|model| {
                time > self.cutoff || (time == self.cutoff && model.corrects_initial_point())
            })
    }

    pub fn at(&self, time: i64) -> Point {
        let time = time.clamp(self.start, self.end);
        let after = self.points.partition_point(|p| p.time <= time);
        let left = self.points[after - 1];
        let point = self
            .points
            .get(after)
            .map_or(left, |right| left.interpolate(right, time));
        if let Some(model) = self
            .forecast
            .as_ref()
            .filter(|model| time > model.initial.time)
        {
            return model.at(time, point.available);
        }
        point
    }

    pub fn x(&self, t: i64) -> f64 {
        (t - self.start) as f64 / (self.end - self.start).max(1) as f64 * 1000.
    }

    fn plot_paths(
        &self,
        points: &[Point],
        forecast: Option<&Forecast>,
        collector: &mut MarkCollector,
    ) -> [String; 2] {
        let mut paths = [String::new(), String::new()];
        let mut emit = |point: Point| {
            let visible = point.ratios().map(|ratio| ratio.min(MAX_RATIO));
            let first = paths[0].is_empty();
            collector.observe(point.time - self.start, visible, first);
            let x = self.x(point.time);
            for (path, ratio) in paths.iter_mut().zip(visible) {
                let y = plot_y(ratio);
                if first {
                    write!(path, "M{x:.3},{y:.3}l0,0").unwrap();
                } else {
                    write!(path, "L{x:.3},{y:.3}").unwrap();
                }
            }
        };
        let sample =
            |point: Point| forecast.map_or(point, |model| model.at(point.time, point.available));
        emit(points[0]);
        for pair in points.windows(2) {
            let (left, right) = (pair[0], pair[1]);
            refine_plot_interval(left, right, &sample, &mut emit);
            emit(right);
        }
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 上限以上は無限も含めて同じ高さに描く() {
        assert_eq!(plot_y(0.), 130.);
        assert!(plot_y(1.05) > plot_y(MAX_RATIO));
        for ratio in [1.1, 1.10001, f64::INFINITY] {
            assert_eq!(plot_y(ratio), 14.);
        }
    }
}
