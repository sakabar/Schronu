use schronu_shared::rho::RhoHistory;
use std::collections::BTreeMap;
use std::fmt::Write;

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
        let available = i128::from(self.available);
        let ratio = |n: i128, d: i128| {
            if d > 0 {
                n as f64 / d as f64
            } else {
                f64::INFINITY
            }
        };
        [
            ratio(self.one + self.repeat, available),
            ratio(self.one, available - self.repeat),
        ]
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
    pub start: i64,
    pub end: i64,
    pub cutoff: i64,
}

impl Series {
    pub fn build(report: &RhoHistory) -> Self {
        let start = report.start;
        let end = report.end;
        let cutoff = if report.today {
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
        for task in report.completed.iter().filter(|row| row.end > start) {
            let class = usize::from(task.repetitive);
            let began = task.end.saturating_sub(task.actual);
            let stop = task.end.min(began.saturating_add(task.estimate));
            let elapsed = start.saturating_sub(began).max(0);
            remaining[class] += i128::from(task.estimate.saturating_sub(elapsed).max(0));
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
            let available = 60 * ((end - time) / 60).min(free.get(index).copied().unwrap_or(0));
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
        let mut result = Self {
            points,
            paths: Default::default(),
            start,
            end,
            cutoff,
        };
        result.paths = result.plot_paths();
        result
    }

    pub fn at(&self, time: i64) -> Point {
        let time = time.clamp(self.start, self.cutoff);
        let after = self.points.partition_point(|p| p.time <= time);
        let left = self.points[after - 1];
        let Some(right) = self.points.get(after) else {
            return left;
        };
        left.interpolate(right, time)
    }

    pub fn x(&self, t: i64) -> f64 {
        (t - self.start) as f64 / (self.end - self.start).max(1) as f64 * 1000.
    }

    fn plot_paths(&self) -> [String; 2] {
        let mut paths = [String::new(), String::new()];
        for (series, path) in paths.iter_mut().enumerate() {
            let mut previous_zone = None;
            let mut previous_time = None;
            let mut emit = |point: Point| {
                let value = point.ratios()[series];
                let (zone, y) = plot_position(value);
                let x = self.x(point.time);
                if previous_zone == Some(zone) || previous_time == Some(point.time) {
                    write!(path, "L{x:.3},{y:.3}").unwrap();
                } else {
                    write!(path, "M{x:.3},{y:.3}l0,0").unwrap();
                }
                previous_zone = Some(zone);
                previous_time = Some(point.time);
            };
            emit(self.points[0]);
            for pair in self.points.windows(2) {
                let (left, right) = (pair[0], pair[1]);
                if left.time < right.time {
                    // Work is linear here, capacity is constant. Each ratio is monotone
                    // until this interval ends, so locate each rail crossing to the second.
                    let end = Point {
                        available: left.available,
                        ..right
                    };
                    let mut lower = left.time;
                    while lower < end.time {
                        let zone_at =
                            |t| plot_position(left.interpolate(&end, t).ratios()[series]).0;
                        let current = zone_at(lower);
                        if current == zone_at(end.time) {
                            break;
                        }
                        let mut lo = lower;
                        let mut hi = end.time;
                        while hi - lo > 1 {
                            let mid = lo + (hi - lo) / 2;
                            if zone_at(mid) == current {
                                lo = mid;
                            } else {
                                hi = mid;
                            }
                        }
                        if lo > lower {
                            emit(left.interpolate(&end, lo));
                        }
                        emit(left.interpolate(&end, hi));
                        lower = hi;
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

fn plot_position(ratio: f64) -> (u8, f64) {
    if ratio.is_infinite() {
        (2, 4.)
    } else if ratio > 1. {
        (1, 16.)
    } else {
        (0, 130. - 100. * ratio)
    }
}
