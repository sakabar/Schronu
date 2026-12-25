use super::*;
use crate::application::daily_capacity::LogicalDateTimePolicyExt;
use crate::application::daily_capacity::{DailyLoadAccumulator, DailyLoadDayInput};
use crate::application::task_use_case::pend_task_until;
use crate::entity::task::TaskHandle;
use std::collections::BTreeMap;

pub(crate) const DAYS: i64 = 28;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ParentDeferral {
    pub task_id: Uuid,
    pub name: String,
    pub pending_until: DateTime<Local>,
}

#[derive(Default)]
pub(crate) struct Plan {
    pub skipped: Vec<SkippedTask>,
    updates: Vec<(Uuid, DateTime<Local>)>,
    // 保留を必要とした移動対象のIDで参照する。親ごとに最後の変更だけを残す。
    pub parent_deferrals: HashMap<Uuid, ParentDeferral>,
    pub moves: Vec<PackedTask>,
    pub before: BTreeMap<NaiveDate, i64>,
    pub after: BTreeMap<NaiveDate, i64>,
}

struct Calendar {
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    now: DateTime<Local>,
    capacity: BTreeMap<NaiveDate, i64>,
    repetitive: HashSet<Uuid>,
}

fn lookup(repo: &(impl ScheduleSource + ?Sized), id: Uuid) -> Result<TaskHandle, ApplicationError> {
    repo.lookup_task(id)
        .map_err(ApplicationError::TaskTree)?
        .ok_or(ApplicationError::TaskNotFound(id))
}

impl Calendar {
    fn ordered_candidates(
        &self,
        schedule: &[ScheduledTaskView],
        date: NaiveDate,
        current: i64,
    ) -> Result<Vec<(NaiveDate, PackCandidate)>, ApplicationError> {
        let mut candidates = Vec::new();
        for c in collect_candidates(schedule, &[date])? {
            if self.repetitive.contains(&c.task_id) || c.work_seconds > -current + 60 {
                continue;
            }
            let source = self.policy.try_logical_date(c.planned_start)?;
            if self.capacity.contains_key(&source) {
                candidates.push((source, c));
            }
        }
        candidates.sort_by_key(|(source, c)| {
            (
                *source,
                Reverse(c.work_seconds),
                Reverse(c.priority),
                c.planned_start,
                c.task_id,
            )
        });
        Ok(candidates)
    }

    // 「暦」と同じく開始論理日で集計し、予定のない日は累積を進めない。
    fn loads(
        &self,
        schedule: &[ScheduledTaskView],
        refill: Option<NaiveDate>,
    ) -> Result<BTreeMap<NaiveDate, i64>, ApplicationError> {
        let mut inputs = BTreeMap::new();
        let empty = |free_time_minutes| DailyLoadDayInput {
            free_time_minutes,
            total_work_seconds: 0,
            repetitive_work_seconds: 0,
            adjustable_work_seconds: 0,
        };
        // 前倒しで空になった移動元だけ、次の試算の基準値を作業量0で求める。
        if let Some(date) = refill {
            inputs.insert(date, empty(self.capacity[&date]));
        }
        let mut counted = HashSet::new();
        for row in schedule {
            let date = row
                .logical_date_time_policy
                .try_logical_date(row.scheduled_start)?;
            let Some(&free_time_minutes) = self.capacity.get(&date) else {
                continue;
            };
            let input = inputs
                .entry(date)
                .or_insert_with(|| empty(free_time_minutes));
            input.total_work_seconds += row.scheduled_work_seconds;
            if row.is_projected() || self.repetitive.contains(&row.source_task_id()) {
                input.repetitive_work_seconds += row.scheduled_work_seconds;
            }
            if row.advanceable_days(self.now)? > 0 && counted.insert((date, row.occurrence)) {
                input.adjustable_work_seconds += row.task.estimated_work_seconds;
            }
        }
        let mut acc = DailyLoadAccumulator::default();
        Ok(inputs
            .into_iter()
            .map(|(date, input)| (date, acc.advance(input).accumulated_rho_diff_seconds))
            .collect())
    }
}

fn fits(
    repo: &(impl ScheduleSource + ?Sized),
    schedule: &[ScheduledTaskView],
    task: &PackedTask,
    offset: i64,
    free: &mut dyn FreeTimeManagerTrait,
) -> Result<bool, ApplicationError> {
    let policy = repo.datetime_policy();
    let segments = schedule
        .iter()
        .filter(|row| row.actual_task_id() == Some(task.task_id))
        .collect::<Vec<_>>();
    let Some(first) = segments.first() else {
        return Ok(false);
    };
    // 仮配置後の実予定で、分割された子も最終区間まで終了していることを確認する。
    if !first.is_leaf() {
        for child in lookup(repo, task.task_id)?
            .get_children()
            .map_err(ApplicationError::TaskTree)?
        {
            if child.get_status().map_err(ApplicationError::TaskTree)? == Status::Done {
                continue;
            }
            let id = child.get_id().map_err(ApplicationError::TaskTree)?;
            let end = schedule
                .iter()
                .filter(|row| row.actual_task_id() == Some(id))
                .map(|row| row.scheduled_end)
                .max();
            if end.is_none_or(|end| end > first.scheduled_start) {
                return Ok(false);
            }
        }
    }
    placement_fits_target_day(
        &segments,
        PackTargetDay {
            date: task.target_date,
            end: policy.try_logical_date_end(task.target_date, offset)?,
        },
        task.work_seconds,
        first.task.atomic,
        free,
    )
}

struct PendingChange {
    task: TaskHandle,
    status: Status,
    until: DateTime<Local>,
}

impl PendingChange {
    fn snapshot(task: TaskHandle) -> Result<Self, ApplicationError> {
        Ok(Self {
            status: task.get_orig_status().map_err(ApplicationError::TaskTree)?,
            until: task
                .get_pending_until()
                .map_err(ApplicationError::TaskTree)?,
            task,
        })
    }

    fn restore(&self) -> Result<(), ApplicationError> {
        self.task
            .set_pending_state(self.status, self.until)
            .map_err(ApplicationError::TaskTree)
    }
}

fn defer_parent(
    child: &TaskHandle,
    source: NaiveDate,
    now: DateTime<Local>,
    free: &mut dyn FreeTimeManagerTrait,
    offset: i64,
) -> Result<Option<(PendingChange, ParentDeferral)>, ApplicationError> {
    let policy = free.logical_date_time_policy();
    use crate::application::daily_capacity::find_defer_time_on_date;
    use crate::application::task_use_case::deadline_pending_limit;
    let Some(parent) = child.parent().map_err(ApplicationError::TaskTree)? else {
        return Ok(None);
    };
    let attr = parent.get_attr().map_err(ApplicationError::TaskTree)?;
    if attr.get_fixed_start()
        || attr.get_repetition_interval_days_opt().is_some()
        || *attr.get_orig_status() == Status::Done
    {
        return Ok(None);
    }
    let Some(until) = find_defer_time_on_date(source, now, free, offset)? else {
        return Ok(None);
    };
    // 通常の延期は翌日以降も検索するが、ここでは元の論理日だけを許す。
    if policy.try_logical_date(until)? != source
        || (*attr.get_orig_status() == Status::Pending && *attr.get_pending_until() >= until)
    {
        return Ok(None);
    }
    let task_id = *attr.get_id();
    if let Some(deadline) = *attr.get_deadline_time_opt() {
        if until > deadline_pending_limit(&parent, task_id, deadline)? {
            return Ok(None);
        }
    }
    let original = PendingChange::snapshot(parent)?;
    pend_task_until(&original.task, until)?;
    Ok(Some((
        original,
        ParentDeferral {
            task_id,
            name: attr.get_name().to_owned(),
            pending_until: until,
        },
    )))
}

pub(crate) fn plan(
    repo: &dyn TaskRepositoryTrait,
    free: &mut dyn FreeTimeManagerTrait,
    last: NaiveDate,
    offset: i64,
) -> Result<Plan, ApplicationError> {
    let copy = crate::application::schedule_source::Simulation::new(repo)
        .map_err(ApplicationError::TaskTree)?;
    simulate(&copy, free, last, offset)
}

// 呼出元から渡された独立した複製だけを変更する。
pub(crate) fn simulate(
    repo: &(impl ScheduleSource + ?Sized),
    free: &mut dyn FreeTimeManagerTrait,
    last: NaiveDate,
    offset: i64,
) -> Result<Plan, ApplicationError> {
    let policy = repo.datetime_policy();
    let now = repo.now();
    let today = policy.try_logical_date(now)?;
    if !(0..DAYS).contains(&(last - today).num_days()) {
        return Err(ApplicationError::InvalidInput {
            field: "dist_date",
            reason: "must be within the 28 logical days starting today",
        });
    }
    let mut calendar = Calendar {
        policy: repo.datetime_policy(),
        now,
        capacity: BTreeMap::new(),
        repetitive: HashSet::new(),
    };
    for date in today.iter_days().take(DAYS as usize) {
        calendar.capacity.insert(
            date,
            calculate_free_time_minutes_for_logical_date_with_end_of_day_offset_minutes(
                &date, now, free, offset,
            )?,
        );
    }
    let mut schedule = get_schedule_with_first_available_time_overrides(repo, &HashMap::new())?;
    for id in schedule
        .iter()
        .filter_map(ScheduledTaskView::actual_task_id)
        .collect::<HashSet<_>>()
    {
        if lookup(repo, id)?
            .get_inherited_repetition_interval_days_opt()
            .map_err(ApplicationError::TaskTree)?
            .is_some()
        {
            calendar.repetitive.insert(id);
        }
    }
    let dates = today
        .iter_days()
        .take_while(|d| *d <= last)
        .collect::<Vec<_>>();
    let initial = collect_candidates(
        schedule.iter().filter(|row| {
            !row.task.fixed_start
                && row.task.pending_until.is_some()
                && row.task.repetition_interval_days.is_none()
        }),
        &dates,
    )?;
    let mut skipped = Vec::new();
    for c in initial {
        if !calendar.repetitive.contains(&c.task_id)
            && calendar
                .capacity
                .contains_key(&policy.try_logical_date(c.planned_start)?)
        {
            skipped.push(SkippedTask {
                task_id: c.task_id,
                name: c.name,
                priority: c.priority,
                required_work_seconds: c.work_seconds,
            });
        }
    }
    record_pack(PackEvent::Candidates(skipped.len()));
    let before = calendar.loads(&schedule, None)?;
    let mut after = before.clone();
    let mut parent_deferrals = HashMap::<Uuid, ParentDeferral>::new();
    let mut moves: Vec<PackedTask> = Vec::new();
    for date in today.iter_days().take_while(|d| *d <= last) {
        let target = PackTargetDay {
            date,
            end: policy.try_logical_date_end(date, offset)?,
        };
        // 固定の行動不能時間だけで連続枠がない場合、他の候補を動かしても結果は変わらない。
        let mut no_atomic_window = HashSet::new();
        // 前倒しで別のタスクの予定日も変わるため、採用のたびに移動元を選び直す。
        let mut remaining = after.get(&date).copied();
        if remaining.is_none() && moves.iter().any(|m| m.source_date == date) {
            remaining = calendar.loads(&schedule, Some(date))?.get(&date).copied();
        }
        'fill: while let Some(current) = remaining {
            if current >= -60 {
                break;
            }
            for (source, c) in calendar.ordered_candidates(&schedule, date, current)? {
                let Some(row) = schedule
                    .iter()
                    .find(|s| s.actual_task_id() == Some(c.task_id))
                else {
                    continue;
                };
                let Some(old) = row.task.pending_until else {
                    continue;
                };
                if row.task.fixed_start
                    || row.task.repetition_interval_days.is_some()
                    || policy.try_logical_date(old)? <= date
                {
                    continue;
                }
                let start = policy
                    .try_logical_date_start(date)?
                    .max(row.task.start_time)
                    .max(now);
                if no_atomic_window.contains(&c.task_id) {
                    continue;
                }
                let Some(at) = find_placement_start(
                    repo,
                    free,
                    start,
                    target,
                    &mut no_atomic_window,
                    PlacementRequest {
                        task_id: c.task_id,
                        work_seconds: c.work_seconds,
                        atomic: row.task.atomic,
                    },
                )?
                else {
                    continue;
                };
                if at >= old {
                    continue;
                }
                let original_task = PendingChange::snapshot(lookup(repo, c.task_id)?)?;
                pend_task_until(&original_task.task, at)?;
                let mut trial =
                    get_schedule_with_first_available_time_overrides(repo, &HashMap::new())?;
                let mut loads = calendar.loads(&trial, None)?;
                let mut parent_change = None;
                if loads.get(&date).is_some_and(|&value| value >= 0) {
                    parent_change = defer_parent(&original_task.task, source, now, free, offset)?;
                    if parent_change.is_some() {
                        trial = get_schedule_with_first_available_time_overrides(
                            repo,
                            &HashMap::new(),
                        )?;
                        loads = calendar.loads(&trial, None)?;
                    }
                }
                let proposed = PackedTask {
                    task_id: c.task_id,
                    name: c.name,
                    priority: c.priority,
                    source_date: source,
                    target_date: date,
                    work_seconds: c.work_seconds,
                };
                let mut valid = loads
                    .get(&date)
                    .is_some_and(|&value| current < value && value < 0)
                    && loads.range(..date).eq(after.range(..date))
                    && fits(repo, &trial, &proposed, offset, free)?;
                if valid {
                    for previous in &moves {
                        if !fits(repo, &trial, previous, offset, free)? {
                            valid = false;
                            break;
                        }
                    }
                }
                if valid {
                    // 先行作業の試算で一時保留した親を、今回は直接前倒しする。
                    parent_deferrals.retain(|_, previous| previous.task_id != c.task_id);
                    if let Some((_, parent)) = parent_change {
                        parent_deferrals.retain(|_, previous| previous.task_id != parent.task_id);
                        parent_deferrals.insert(c.task_id, parent);
                    }
                    moves.push(proposed);
                    schedule = trial;
                    remaining = loads.get(&date).copied();
                    after = loads;
                    continue 'fill;
                }
                if let Some((original, _)) = parent_change {
                    original.restore()?;
                }
                original_task.restore()?;
            }
            break;
        }
    }
    let moved = moves.iter().map(|m| m.task_id).collect::<HashSet<_>>();
    skipped.retain(|c| !moved.contains(&c.task_id));
    let mut updates = Vec::new();
    for movement in &moves {
        let id = movement.task_id;
        updates.push((
            id,
            lookup(repo, id)?
                .get_pending_until()
                .map_err(ApplicationError::TaskTree)?,
        ));
        if let Some(parent) = parent_deferrals.get(&id) {
            updates.push((parent.task_id, parent.pending_until));
        }
    }
    Ok(Plan {
        skipped,
        updates,
        parent_deferrals,
        moves,
        before,
        after,
    })
}

pub(crate) fn apply(repo: &dyn TaskRepositoryTrait, plan: &Plan) -> Result<(), ApplicationError> {
    let changes = plan
        .updates
        .iter()
        .map(|&(id, until)| Ok((PendingChange::snapshot(lookup(repo, id)?)?, until)))
        .collect::<Result<Vec<_>, ApplicationError>>()?;
    for (index, (original, until)) in changes.iter().enumerate() {
        if let Err(error) = pend_task_until(&original.task, *until) {
            for (previous, _) in changes[..index].iter().rev() {
                previous.restore()?;
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
