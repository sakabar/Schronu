use super::{MeasuredTask, Point};
use schronu_shared::rho::{RhoPlanSegment, RhoTaskPlan};
use std::collections::{BTreeMap, BTreeSet};

mod reschedule;
pub(super) use reschedule::reschedule;

#[derive(PartialEq)]
pub(super) struct Forecast {
    pub(super) initial: Point,
    segments: Vec<ForecastSegment>,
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

#[derive(PartialEq)]
struct ForecastSegment {
    plan: RhoPlanSegment,
    until: i64,
    baseline: i128,
    budget: i128,
}

impl ForecastSegment {
    fn at(&self, time: i64) -> i128 {
        (consumed(&self.plan, time.min(self.until)) - self.baseline).clamp(0, self.budget)
    }

    // Keep the reservation's original consumption rate; stop once its task budget runs out.
    fn limit(&mut self, remaining: &mut i128) {
        if self.budget > *remaining {
            self.budget = *remaining;
            let duration = i128::from(self.plan.end - self.plan.start);
            let work = i128::from(self.plan.work);
            if duration > 0 && work > 0 {
                let target = self.baseline + self.budget;
                let seconds = (duration * target + work - 1) / work;
                self.until = self.plan.start + seconds as i64;
            }
        }
        *remaining -= self.budget;
    }
}

impl Forecast {
    pub(super) fn new(
        initial: Point,
        plans: &[RhoPlanSegment],
        completions: &[(i64, RhoTaskPlan)],
        measured: &[MeasuredTask<'_>],
    ) -> Self {
        let mut segments: Vec<_> = plans
            .iter()
            .map(|plan| {
                let baseline = if measured.is_empty() {
                    0
                } else {
                    consumed(plan, initial.time)
                };
                ForecastSegment {
                    plan: plan.clone(),
                    until: i64::MAX,
                    baseline,
                    budget: i128::from(plan.work) - baseline,
                }
            })
            .collect();
        for task in measured {
            let mut remaining =
                i128::from(task.plan.work) - i128::from(task.budget_end - task.start);
            for &index in &task.plan.segments {
                if let Some(segment) = segments.get_mut(index) {
                    segment.limit(&mut remaining);
                }
            }
        }
        let mut releases = BTreeMap::<_, [i128; 2]>::new();
        for (completed, task) in completions {
            let already_released = !measured.is_empty() && *completed <= initial.time;
            let mut residual = if already_released {
                0
            } else {
                i128::from(task.work)
            };
            for &index in &task.segments {
                if let Some(segment) = segments.get_mut(index) {
                    segment.until = segment.until.min(*completed);
                    residual -= segment.at(*completed);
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

    pub(super) fn at(&self, time: i64, available: i64) -> Point {
        let mut remaining = [self.initial.one, self.initial.repeat];
        for segment in &self.segments {
            remaining[usize::from(segment.plan.repetitive)] -= segment.at(time);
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

    pub(super) fn extend_times(&self, times: &mut BTreeSet<i64>, cutoff: i64, end: i64) {
        for scheduled in &self.segments {
            let segment = &scheduled.plan;
            for time in [
                scheduled.until,
                segment.start,
                segment.end,
                segment
                    .start
                    .saturating_add(i64::from(segment.end <= segment.start)),
            ] {
                if cutoff < time && time <= end {
                    times.insert(time);
                }
            }
        }
        times.extend(self.releases.range(cutoff..=end).map(|(&time, _)| time));
    }

    pub(super) fn released_at(&self, time: i64) -> Option<&[i128; 2]> {
        self.releases.get(&time)
    }

    pub(super) fn corrects_initial_point(&self) -> bool {
        self.releases.range(..=self.initial.time).next().is_some()
    }
}
