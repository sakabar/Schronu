use super::{consumed, Forecast, ForecastSegment, MeasuredTask, Point};
use crate::client::rho_activity::RhoActivity;
use schronu_shared::rho::{RhoHistory, RhoPlanSegment, RhoReservation};
use std::collections::{BTreeMap, BTreeSet};

struct Job<'a> {
    task_id: Option<&'a str>,
    remaining: i128,
    repetitive: bool,
    available_at: i64,
    movable: bool,
}

/// Rebuild only the future. Saved reservation windows and measured work remain distinct.
pub(in crate::app::rho_graph::series) fn reschedule(
    report: &RhoHistory,
    initial: Point,
    activity: &RhoActivity,
    measured: &[MeasuredTask<'_>],
) -> Option<Forecast> {
    let reservations = report.reservations.as_ref()?;
    let first = measured.iter().min_by_key(|task| task.started_at_ms)?;
    let mut jobs = Vec::<Job<'_>>::new();
    let mut indices = BTreeMap::<&str, usize>::new();
    let mut fixed = Vec::<(usize, &RhoReservation)>::new();
    for reservation in reservations {
        let id = reservation.task_id.as_deref();
        let index = if let Some(&index) = id.and_then(|id| indices.get(id)) {
            index
        } else {
            let remaining = match id {
                Some(id) => report.tasks.get(id).map_or(0, |task| task.work),
                None => reservation.plan.work,
            };
            let index = jobs.len();
            jobs.push(Job {
                task_id: id,
                remaining: i128::from(remaining.max(0)),
                repetitive: reservation.plan.repetitive,
                available_at: i64::MAX,
                movable: false,
            });
            if let Some(id) = id {
                indices.insert(id, index);
            }
            index
        };
        let job = &mut jobs[index];
        if !reservation.fixed {
            job.available_at = job.available_at.min(reservation.plan.start);
            job.movable = true;
        } else if !id.is_some_and(|id| activity.completed_tasks.contains(id)) {
            fixed.push((index, reservation));
        }
    }
    // A task may have no saved future interval left at all.
    for (id, plan) in &report.tasks {
        if !indices.contains_key(id.as_str()) {
            indices.insert(id, jobs.len());
            jobs.push(Job {
                task_id: Some(id),
                remaining: i128::from(plan.work.max(0)),
                repetitive: plan.repetitive,
                available_at: initial.time,
                movable: true,
            });
        }
    }
    for task in measured {
        if let Some(&index) = indices.get(task.task_id) {
            jobs[index].remaining -= i128::from(task.budget_end - task.start);
        }
    }
    for job in &mut jobs {
        job.remaining = if job
            .task_id
            .is_some_and(|id| activity.completed_tasks.contains(id))
        {
            0
        } else {
            job.remaining.max(0)
        };
    }
    let first_index = *indices.get(first.task_id)?;
    jobs[first_index].movable = true;
    jobs[first_index].available_at = initial.time;
    let mut queue: Vec<_> = (0..jobs.len()).filter(|&i| jobs[i].movable).collect();
    // Reservation order is stable, including split tasks and equal start times.
    queue.sort_by_key(|&index| (index != first_index, jobs[index].available_at));

    let mut boundaries = BTreeSet::from([initial.time, report.end]);
    boundaries.extend((report.start..report.end).step_by(60));
    for job in &jobs {
        boundaries.insert(job.available_at);
    }
    for (_, reservation) in &fixed {
        boundaries.insert(reservation.plan.start);
        boundaries.insert(
            reservation
                .plan
                .end
                .max(reservation.plan.start.saturating_add(1)),
        );
    }
    let mut time = initial.time;
    let mut segments = Vec::new();
    for boundary in boundaries
        .into_iter()
        .filter(|&time| initial.time < time && time <= report.end)
    {
        while time < boundary {
            let current = queue.iter().copied().find(|&i| jobs[i].remaining > 0);
            let occupied = fixed
                .iter()
                .any(|(_, reservation)| active(reservation, time));
            let free = usize::try_from((time - report.start).div_euclid(60))
                .ok()
                .and_then(|minute| report.free_minutes.get(minute))
                .copied()
                .unwrap_or(false);
            let working = current.filter(|&i| free && !occupied && jobs[i].available_at <= time);
            let stop = working.map_or(boundary, |i| {
                time + jobs[i].remaining.min(i128::from(boundary - time)) as i64
            });
            for &(index, reservation) in &fixed {
                if !active(reservation, time) {
                    continue;
                }
                let baseline = consumed(&reservation.plan, time);
                let work = consumed(&reservation.plan, stop) - baseline;
                if work > 0 {
                    let mut segment = ForecastSegment {
                        plan: reservation.plan.clone(),
                        until: stop,
                        baseline,
                        budget: work,
                    };
                    segment.limit(&mut jobs[index].remaining);
                    if segment.budget > 0 {
                        segments.push(segment);
                    }
                }
            }
            if let Some(index) = working {
                let work = stop - time;
                append_work(&mut segments, time, stop, jobs[index].repetitive);
                jobs[index].remaining -= i128::from(work);
            }
            time = stop;
        }
    }
    Some(Forecast {
        initial,
        segments,
        releases: BTreeMap::new(),
    })
}

fn active(reservation: &RhoReservation, time: i64) -> bool {
    reservation.plan.start <= time
        && time
            < reservation
                .plan
                .end
                .max(reservation.plan.start.saturating_add(1))
}

fn append_work(segments: &mut Vec<ForecastSegment>, start: i64, end: i64, repetitive: bool) {
    if let Some(last) = segments.last_mut().filter(|last| {
        last.plan.end == start
            && last.plan.repetitive == repetitive
            && last.baseline == 0
            && last.plan.work == last.plan.end - last.plan.start
            && last.until == last.plan.end
    }) {
        last.plan.end = end;
        last.plan.work += end - start;
        last.until = end;
        last.budget += i128::from(end - start);
    } else {
        segments.push(ForecastSegment {
            plan: RhoPlanSegment {
                start,
                end,
                work: end - start,
                repetitive,
            },
            until: end,
            baseline: 0,
            budget: i128::from(end - start),
        });
    }
}
