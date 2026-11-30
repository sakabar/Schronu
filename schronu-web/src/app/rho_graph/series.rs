use schronu_shared::rho::{RhoCompletion, RhoHistory, RhoPlanSegment, RhoTaskPlan};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

pub(super) const MAX_RATIO: f64 = 1.1;
pub(super) const CROSSING_LEVELS: [f64; 2] = [0.0, 1.0];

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
        let interpolate =
            |a, b| a + (b - a) * i128::from(time - self.time) / i128::from(right.time - self.time);
        Point {
            time,
            one: interpolate(self.one, right.one),
            repeat: interpolate(self.repeat, right.repeat),
            available: self.available,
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
    pub crossing_minutes: [BTreeSet<i64>; 2],
    pub forecast_from: Option<i64>,
    forecast: Option<Forecast>,
    pub start: i64,
    pub end: i64,
    pub cutoff: i64,
}

#[derive(PartialEq)]
struct Forecast {
    initial: Point,
    segments: Vec<(RhoPlanSegment, i64)>,
    releases: BTreeMap<i64, [i128; 2]>,
}

fn consumed(segment: &RhoPlanSegment, time: i64) -> i128 {
    if segment.end <= segment.start {
        return i128::from(segment.work) * i128::from(time > segment.start);
    }
    i128::from(segment.work)
        * i128::from((time - segment.start).clamp(0, segment.end - segment.start))
        / i128::from(segment.end - segment.start)
}

impl Forecast {
    fn new(initial: Point, plans: &[RhoPlanSegment], completions: &[(i64, RhoTaskPlan)]) -> Self {
        let mut segments: Vec<_> = plans.iter().cloned().map(|plan| (plan, i64::MAX)).collect();
        let mut releases = BTreeMap::<_, [i128; 2]>::new();
        for (completed, task) in completions {
            let mut residual = i128::from(task.work);
            for &index in &task.segments {
                if let Some((plan, until)) = segments.get_mut(index) {
                    *until = *completed;
                    residual -= consumed(plan, *completed);
                }
            }
            if residual > 0 {
                releases.entry(*completed).or_default()[usize::from(task.repetitive)] += residual;
            }
        }
        Self {
            initial,
            segments,
            releases,
        }
    }

    fn at(&self, time: i64, available: i64) -> Point {
        let mut remaining = [self.initial.one, self.initial.repeat];
        for (segment, until) in &self.segments {
            remaining[usize::from(segment.repetitive)] -= consumed(segment, time.min(*until));
        }
        for released in self.releases.range(..=time).map(|(_, work)| work) {
            remaining[0] -= released[0];
            remaining[1] -= released[1];
        }
        Point {
            time,
            one: remaining[0].max(0),
            repeat: remaining[1].max(0),
            available,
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

fn remaining_capacity(end: i64, time: i64, free_minutes: i64) -> i64 {
    60 * ((end - time).max(0) / 60).min(free_minutes)
}

impl Series {
    pub fn build(report: &RhoHistory, completions: &[(i64, RhoTaskPlan)]) -> Self {
        let start = report.start;
        let end = report.end;
        let future = report.observed < start && !report.today;
        let cutoff = if future {
            start
        } else if report.today {
            report.observed.clamp(start, end)
        } else {
            end
        };
        let mut changes: BTreeMap<i64, Change> = BTreeMap::new();
        changes.entry(cutoff).or_default();
        for minute in (start..=cutoff).step_by(60) {
            changes.entry(minute).or_default();
            if minute < cutoff {
                changes.entry(minute + 1).or_default();
            }
        }
        let mut remaining = [i128::from(report.one), i128::from(report.repeat)];
        let mut active = [0_i128; 2];
        for task in report
            .completed
            .iter()
            .filter(|row| !future && row.end > start)
        {
            let class = usize::from(task.repetitive);
            let began = task.end.saturating_sub(task.actual);
            let stop = task.end.min(began.saturating_add(task.estimate));
            remaining[class] += i128::from(completed_work_remaining(task, start));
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
            if task.end <= cutoff {
                changes.entry(task.end).or_default().released[class] +=
                    i128::from(task.estimate.saturating_sub(task.actual).max(0));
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
            let index = ((time - start) / 60) as usize;
            let available = remaining_capacity(end, time, free.get(index).copied().unwrap_or(0));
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
        let forecast_from = (report.today || future)
            .then_some(cutoff)
            .filter(|time| *time < end);
        let forecast = (report.today || future)
            .then(|| Forecast::new(*points.last().unwrap(), &report.forecast, completions));
        if let Some(model) = &forecast {
            let mut times = BTreeSet::from([cutoff, end]);
            for minute in (start..=end).step_by(60) {
                for time in [minute, minute + 1] {
                    if cutoff < time && time <= end {
                        times.insert(time);
                    }
                }
            }
            for (segment, _) in &model.segments {
                for time in [segment.start, segment.start.saturating_add(1), segment.end] {
                    if cutoff < time && time <= end {
                        times.insert(time);
                    }
                }
            }
            times.extend(model.releases.range(cutoff..=end).map(|(&time, _)| time));
            for time in times {
                let index = ((time - start) / 60) as usize;
                let available =
                    remaining_capacity(end, time, free.get(index).copied().unwrap_or(0));
                let point = model.at(time, available);
                if let Some(released) = model.releases.get(&time) {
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
            crossing_minutes: Default::default(),
            paths: Default::default(),
            start,
            end,
            cutoff,
        };
        let mut crossing_minutes = Default::default();
        if !future {
            result.paths =
                result.plot_paths(&result.points[..history_length], &mut crossing_minutes);
        }
        if result.forecast_from.is_some() {
            result.forecast_paths =
                result.plot_paths(&result.points[history_length..], &mut crossing_minutes);
        }
        result.crossing_minutes = crossing_minutes;
        result
    }

    pub fn at(&self, time: i64) -> Point {
        let time = time.clamp(self.start, self.end);
        let after = self.points.partition_point(|p| p.time <= time);
        let left = self.points[after - 1];
        if let Some(model) = self
            .forecast
            .as_ref()
            .filter(|model| time > model.initial.time)
        {
            return model.at(time, left.available);
        }
        let Some(right) = self.points.get(after) else {
            return left;
        };
        left.interpolate(right, time)
    }

    pub fn x(&self, t: i64) -> f64 {
        (t - self.start) as f64 / (self.end - self.start).max(1) as f64 * 1000.
    }

    fn plot_paths(
        &self,
        points: &[Point],
        crossing_minutes: &mut [BTreeSet<i64>; CROSSING_LEVELS.len()],
    ) -> [String; 2] {
        let mut paths = [String::new(), String::new()];
        for (series, path) in paths.iter_mut().enumerate() {
            let mut previous: Option<(i64, f64)> = None;
            let mut emit = |point: Point| {
                let ratio = point.ratios()[series].min(MAX_RATIO);
                if let Some((time, from)) = previous.filter(|&(_, from)| from != ratio) {
                    // Intersect the same straight segments that are drawn, including vertical jumps.
                    for (level, minutes) in
                        CROSSING_LEVELS.into_iter().zip(crossing_minutes.iter_mut())
                    {
                        let fraction = (level - from) / (ratio - from);
                        if (0.0..=1.0).contains(&fraction) {
                            let elapsed =
                                (time - self.start) as f64 + fraction * (point.time - time) as f64;
                            minutes.insert((elapsed / 60.).floor() as i64);
                        }
                    }
                }
                previous = Some((point.time, ratio));
                let y = plot_y(ratio);
                let x = self.x(point.time);
                if path.is_empty() {
                    write!(path, "M{x:.3},{y:.3}l0,0").unwrap();
                } else {
                    write!(path, "L{x:.3},{y:.3}").unwrap();
                }
            };
            let is_capped = |point: Point| point.ratios()[series] >= MAX_RATIO;
            emit(points[0]);
            for pair in points.windows(2) {
                let (left, right) = (pair[0], pair[1]);
                if left.time < right.time {
                    // Work is linear here, capacity is constant. Each ratio is monotone
                    // until this interval ends, so it can cross the cap only once.
                    let end = Point {
                        available: left.available,
                        ..right
                    };
                    let starts_capped = is_capped(left);
                    if starts_capped != is_capped(end) {
                        let mut lo = left.time;
                        let mut hi = end.time;
                        while hi - lo > 1 {
                            let mid = lo + (hi - lo) / 2;
                            if is_capped(left.interpolate(&end, mid)) == starts_capped {
                                lo = mid;
                            } else {
                                hi = mid;
                            }
                        }
                        if lo > left.time {
                            emit(left.interpolate(&end, lo));
                        }
                        if hi < end.time {
                            emit(left.interpolate(&end, hi));
                        }
                    }
                    if end.available != right.available {
                        emit(end);
                    }
                }
                emit(right);
            }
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
