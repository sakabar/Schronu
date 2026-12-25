use chrono::{DateTime, Duration, Local, NaiveTime, Timelike};
use dendron::{HotNode, InsertAs, Node};
use serde::Serialize;
use std::cmp::{max, min};
use std::collections::BTreeSet;
use std::fmt;
use uuid::Uuid;

use crate::entity::datetime::{
    try_appointment_deadline, DeadlineCalculationError, LogicalDateTimePolicy,
    DEFAULT_END_OF_DAY_OFFSET_MINUTES, DEFAULT_REPETITION_DEADLINE_TIME, DEFAULT_START_OF_DAY_TIME,
};

#[derive(Copy, Clone, Debug, PartialEq, Serialize)]
pub enum Status {
    // 初期状態
    #[serde(rename = "todo")]
    Todo,

    // 優先度が低いなどの理由でスコープアウトした状態
    // 相手ボールの場合は相手の返答をウォッチして適宜つつくという作業があるので、Pendingではない
    #[serde(rename = "pending")]
    Pending,

    // 完了
    #[serde(rename = "done")]
    Done,
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Status::Todo => {
                write!(f, "todo")
            }
            Status::Pending => {
                write!(f, "pending")
            }
            Status::Done => {
                write!(f, "done")
            }
        }
    }
}

pub fn read_status(s: &str) -> Option<Status> {
    let lc = s.to_lowercase();

    if lc == "todo" {
        return Some(Status::Todo);
    } else if lc == "pending" {
        return Some(Status::Pending);
    } else if lc == "done" {
        return Some(Status::Done);
    }

    None
}

#[derive(Copy, Clone, Debug, PartialEq, Serialize)]
pub enum RepetitionAnchor {
    #[serde(rename = "deadline")]
    Deadline,
    #[serde(rename = "completion")]
    Completion,
}

impl fmt::Display for RepetitionAnchor {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            RepetitionAnchor::Deadline => write!(f, "deadline"),
            RepetitionAnchor::Completion => write!(f, "completion"),
        }
    }
}

pub(crate) fn fixed_start_applies_to_schedule(
    fixed_start: bool,
    repetition_interval_days_opt: Option<i64>,
) -> bool {
    fixed_start && repetition_interval_days_opt.is_none()
}

#[derive(Copy, Clone, Debug, Eq, Hash, PartialEq, Serialize)]
pub enum ProjectCategory {
    #[serde(rename = "earning")]
    Earning,
    #[serde(rename = "sustaining")]
    Sustaining,
    #[serde(rename = "recovery")]
    Recovery,
    #[serde(rename = "investment")]
    Investment,
    #[serde(rename = "consumption")]
    Consumption,
}

impl fmt::Display for ProjectCategory {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ProjectCategory::Earning => write!(f, "earning"),
            ProjectCategory::Sustaining => write!(f, "sustaining"),
            ProjectCategory::Recovery => write!(f, "recovery"),
            ProjectCategory::Investment => write!(f, "investment"),
            ProjectCategory::Consumption => write!(f, "consumption"),
        }
    }
}

pub fn read_project_category(s: &str) -> Option<ProjectCategory> {
    match s.to_lowercase().as_str() {
        "earning" | "獲" => Some(ProjectCategory::Earning),
        "sustaining" | "維" => Some(ProjectCategory::Sustaining),
        "recovery" | "回" => Some(ProjectCategory::Recovery),
        "investment" | "資" => Some(ProjectCategory::Investment),
        "consumption" | "消" => Some(ProjectCategory::Consumption),
        _ => None,
    }
}

// Todoの葉タスクを抽出する
pub fn extract_leaf_tasks_from_project(
    task: &TaskHandle,
) -> Result<Vec<TaskHandle>, TaskTreeError> {
    let target_status: Vec<Status> = vec![Status::Todo];
    Ok(extract_leaf_tasks_from_project_rec(task, &target_status)?.leaves)
}

// TodoもしくはPendingの葉タスクを抽出する
pub fn extract_leaf_tasks_from_project_with_pending(
    task: &TaskHandle,
) -> Result<Vec<TaskHandle>, TaskTreeError> {
    let target_status: Vec<Status> = vec![Status::Todo, Status::Pending];
    Ok(extract_leaf_tasks_from_project_rec(task, &target_status)?.leaves)
}

struct LeafExtraction {
    leaves: Vec<TaskHandle>,
    has_unfinished_work: bool,
}

fn extract_leaf_tasks_from_project_rec(
    task: &TaskHandle,
    target_status_arr: &Vec<Status>,
) -> Result<LeafExtraction, TaskTreeError> {
    let is_repeating_task = task.is_repeating_task()?;
    let mut has_active_child = false;
    let mut descendants = Vec::new();
    for child_node in task.node.children() {
        let child_task = TaskHandle {
            node: child_node.clone(),
        };
        let child_is_repeating_task = child_task.is_repeating_task()?;
        let child_is_done = child_node
            .try_borrow_data()
            .map_err(|_| TaskTreeError::Borrow)?
            .get_status()
            == &Status::Done;
        if child_is_repeating_task {
            let mut child_result =
                extract_leaf_tasks_from_project_rec(&child_task, target_status_arr)?;
            has_active_child |= child_result.has_unfinished_work;
            descendants.append(&mut child_result.leaves);
        } else if !child_is_done {
            has_active_child = true;
            let mut child_result =
                extract_leaf_tasks_from_project_rec(&child_task, target_status_arr)?;
            descendants.append(&mut child_result.leaves);
        }
    }

    if !is_repeating_task && target_status_arr.contains(&task.get_status()?) && !has_active_child {
        let new_task = TaskHandle {
            node: task.node.clone(),
        };
        return Ok(LeafExtraction {
            leaves: vec![new_task],
            has_unfinished_work: true,
        });
    }

    Ok(LeafExtraction {
        leaves: descendants,
        has_unfinished_work: if is_repeating_task {
            true
        } else {
            task.get_status()? != Status::Done || has_active_child
        },
    })
}

pub fn round_up_sec_as_minute(seconds: i64) -> i64 {
    seconds / 60 + if seconds % 60 == 0 { 0 } else { 1 }
}

fn validate_repetition_day_start_time(value: Option<NaiveTime>) -> Result<(), TaskTreeError> {
    if value.is_some_and(|time| time.second() != 0 || time.nanosecond() != 0) {
        return Err(TaskTreeError::RepetitionDayStartNotMinuteAligned);
    }
    Ok(())
}

#[derive(Clone)]
pub struct TaskAttr {
    id: Uuid,
    name: String,
    orig_status: Status, // 元々のステータス。orig_status=Pendingの時、時刻によらずPendingのまま。
    status: Status, // 評価後のステータス。pendingはpending_untilを加味して評価され、Todo扱いとなる
    is_on_other_side: bool, // 相手ボールか?
    atomic: bool,   // 分割できないタスクか?
    fixed_start: bool, // raw属性。予定上fixedかは反復間隔も含めて判定する。
    pending_until: DateTime<Local>,
    last_synced_time: DateTime<Local>,

    priority: i64, // 優先度。大きいほど高い

    create_time: DateTime<Local>,               // タスクが生成された日時
    start_time: DateTime<Local>,                // タスクが着手可能になった日時
    end_time_opt: Option<DateTime<Local>>,      // タスクが完了した日時
    deadline_time_opt: Option<DateTime<Local>>, // タスクの〆切

    estimated_work_seconds: i64, // 見積もられた作業時間 (秒)
    actual_work_seconds: i64,    // 実際の作業時間 (秒)
    duration_statistics_excluded: bool,

    repetition_interval_days_opt: Option<i64>,
    duration_statistics: Option<Box<DurationStatistics>>,
    repetition_duration_updates_enabled: bool,
    repetition_day_start_time_opt: Option<NaiveTime>,
    repetition_start_time_opt: Option<NaiveTime>,
    repetition_deadline_time_opt: Option<NaiveTime>,
    repetition_anchor: RepetitionAnchor,
    skipped_occurrence_deadlines: BTreeSet<DateTime<Local>>,
    skip_next_occurrence: bool,
    days_in_advance: i64, // 繰り返しタスクについて、何日前から着手開始可能とするか
    project_category_opt: Option<ProjectCategory>,
    persistent_mutation_revision: u64,
}

/// Running statistics for completed occurrences of a recurring task.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DurationStatistics {
    sample_size: u64,
    mean_duration_seconds: f64,
    m2_duration_seconds_squared: f64,
}

impl DurationStatistics {
    pub(crate) fn new(sample_size: u64, mean: f64, m2: f64) -> Result<Self, &'static str> {
        if !mean.is_finite() || mean < 0.0 || !m2.is_finite() || m2 < 0.0 {
            return Err("mean and M2 must be finite and non-negative");
        }
        if (sample_size == 0 && mean != 0.0)
            || (sample_size > 0 && mean <= 0.0)
            || (sample_size < 2 && m2 != 0.0)
        {
            return Err("mean and M2 must match the sample size");
        }
        Ok(Self {
            sample_size,
            mean_duration_seconds: mean,
            m2_duration_seconds_squared: m2,
        })
    }

    pub(crate) fn sample_standard_deviation(self) -> Option<f64> {
        (self.sample_size >= 2)
            .then(|| (self.m2_duration_seconds_squared / (self.sample_size - 1) as f64).sqrt())
    }

    pub(crate) fn values(self) -> (u64, f64, f64) {
        (
            self.sample_size,
            self.mean_duration_seconds,
            self.m2_duration_seconds_squared,
        )
    }

    /// Welford法で平均と偏差平方和を逐次更新する
    pub(crate) fn with_sample(self, seconds: i64) -> Result<Self, &'static str> {
        if seconds <= 0 {
            return Ok(self);
        }
        let count = self
            .sample_size
            .checked_add(1)
            .ok_or("sample size overflow")?;
        let sample = seconds as f64;
        let delta = sample - self.mean_duration_seconds;
        let mean = self.mean_duration_seconds + delta / count as f64;
        let m2 = self.m2_duration_seconds_squared + delta * (sample - mean);
        Self::new(count, mean, m2)
    }
}

// 生成するタイミングで結果が変わってしまうid, create_time, start_timeは
// 等価性判定には用いない
impl PartialEq for TaskAttr {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.orig_status == other.orig_status
            && self.status == other.status
            && self.is_on_other_side == other.is_on_other_side
            && self.atomic == other.atomic
            && self.fixed_start == other.fixed_start
            && self.pending_until == other.pending_until
            && self.last_synced_time == other.last_synced_time
            && self.priority == other.priority
            // && self.create_time == other.create_time
            // && self.start_time == other.start_time
            && self.end_time_opt == other.end_time_opt
            && self.deadline_time_opt == other.deadline_time_opt
            && self.estimated_work_seconds == other.estimated_work_seconds
            && self.actual_work_seconds == other.actual_work_seconds
            && self.duration_statistics_excluded == other.duration_statistics_excluded
            && self.duration_statistics == other.duration_statistics
            && self.repetition_duration_updates_enabled == other.repetition_duration_updates_enabled
            && self.repetition_interval_days_opt == other.repetition_interval_days_opt
            && self.repetition_day_start_time_opt == other.repetition_day_start_time_opt
            && self.repetition_start_time_opt == other.repetition_start_time_opt
            && self.repetition_deadline_time_opt == other.repetition_deadline_time_opt
            && self.repetition_anchor == other.repetition_anchor
            && self.skipped_occurrence_deadlines == other.skipped_occurrence_deadlines
            && self.skip_next_occurrence == other.skip_next_occurrence
            && self.days_in_advance == other.days_in_advance
            && self.project_category_opt == other.project_category_opt
    }
}

// ツリーを出力した際に複数行にまたがると見映えが悪くなるため、情報を落としている
impl fmt::Debug for TaskAttr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status_checkbox: &str = match self.status {
            Status::Todo => "[ ]",
            Status::Pending => "[-]",
            Status::Done => "[+]",
        };

        f.debug_struct("")
            .field(
                "name",
                &format!(
                    "{} {:02}m/{:02}m {}{}",
                    status_checkbox,
                    round_up_sec_as_minute(self.get_actual_work_seconds()),
                    round_up_sec_as_minute(self.get_estimated_work_seconds()),
                    if self.is_on_other_side {
                        "[待ち]"
                    } else {
                        ""
                    },
                    self.name
                )
                .as_str(),
            )
            .field("id", &self.id)
            // .field("orig_status", &self.orig_status)
            // .field("status", &self.status)
            // .field("pending_until", &self.pending_until)
            // .field("last_synced_time", &self.last_synced_time)
            // .field("priority", &self.priority)
            .finish()
    }
}

impl TaskAttr {
    pub fn with_identity(name: &str, id: Uuid, now: DateTime<Local>) -> Self {
        Self {
            id,
            name: name.to_string(),
            orig_status: Status::Todo,
            status: Status::Todo,
            is_on_other_side: false,
            atomic: false,
            fixed_start: false,
            pending_until: DateTime::<Local>::MIN_UTC.into(),
            last_synced_time: DateTime::<Local>::MIN_UTC.into(),
            priority: 0,
            create_time: now,
            start_time: now,
            end_time_opt: None,
            deadline_time_opt: None,
            estimated_work_seconds: 900,
            actual_work_seconds: 0,
            duration_statistics_excluded: false,
            repetition_interval_days_opt: None,
            duration_statistics: None,
            repetition_duration_updates_enabled: true,
            repetition_day_start_time_opt: None,
            repetition_start_time_opt: None,
            repetition_deadline_time_opt: None,
            repetition_anchor: RepetitionAnchor::Deadline,
            skipped_occurrence_deadlines: Default::default(),
            skip_next_occurrence: false,
            days_in_advance: 0,
            project_category_opt: None,
            persistent_mutation_revision: 0,
        }
    }

    pub fn get_id(&self) -> &Uuid {
        &self.id
    }

    pub fn set_id(&mut self, id: Uuid) {
        self.id = id;
    }

    pub fn get_name(&self) -> &str {
        &self.name
    }

    pub fn set_orig_status(&mut self, orig_status: Status) {
        self.orig_status = orig_status;
        let datetime_policy = LogicalDateTimePolicy::new(DEFAULT_END_OF_DAY_OFFSET_MINUTES);

        // pending_untilが〆切よりも後ろになってしまっている場合はpending_untilを調整する
        if let Some(deadline_time) = self
            .deadline_time_opt
            .filter(|_| self.orig_status == Status::Pending)
        {
            let pending_time_before_deadline =
                datetime_policy.deadline_pending_limit(deadline_time, self.estimated_work_seconds);

            if pending_time_before_deadline < self.pending_until {
                self.pending_until = pending_time_before_deadline;
            }
        }

        // 変わりうるのは、
        // not Done -> Todo (deadlineが近い)
        // Pending -> Todo (pending_until後 かつ start_time後)
        // Todo -> Pending (start_time起因)
        let should_be_todo = (self.orig_status != Status::Done
            && self.last_synced_time > self.start_time
            && self.deadline_time_opt.is_some()
            && datetime_policy.deadline_force_todo_after_start_threshold(
                self.deadline_time_opt.unwrap(),
                max(0, self.estimated_work_seconds - self.actual_work_seconds),
            ) < self.last_synced_time)
            || (self.orig_status != Status::Done
                && self.last_synced_time < self.start_time
                && self.deadline_time_opt.is_some()
                && datetime_policy.deadline_pending_limit(
                    self.deadline_time_opt.unwrap(),
                    self.estimated_work_seconds,
                ) < self.last_synced_time)
            || (self.orig_status == Status::Pending
                && self.last_synced_time > self.pending_until
                && self.last_synced_time > self.start_time);

        self.status = if should_be_todo {
            Status::Todo
        } else if self.orig_status == Status::Todo && self.start_time > self.last_synced_time {
            Status::Pending
        } else {
            self.orig_status
        };
    }

    pub fn get_status(&self) -> &Status {
        &self.status
    }

    pub fn get_orig_status(&self) -> &Status {
        &self.orig_status
    }

    pub fn get_is_on_other_side(&self) -> &bool {
        &self.is_on_other_side
    }

    pub fn set_is_on_other_side(&mut self, is_on_other_side: bool) {
        self.is_on_other_side = is_on_other_side;
    }

    pub fn get_atomic(&self) -> bool {
        self.atomic
    }

    pub fn set_atomic(&mut self, atomic: bool) {
        self.atomic = atomic;
    }

    pub fn get_fixed_start(&self) -> bool {
        self.fixed_start
    }

    pub(crate) fn fixed_start_applies_to_schedule(&self) -> bool {
        fixed_start_applies_to_schedule(self.fixed_start, self.repetition_interval_days_opt)
    }

    pub fn set_fixed_start(&mut self, fixed_start: bool) {
        self.fixed_start = fixed_start;
    }

    // 時刻を入力し、その時刻を用いてpending判定を行う。
    pub fn sync_clock(&mut self, now: DateTime<Local>) {
        self.last_synced_time = now;
        self.set_orig_status(*self.get_orig_status());
    }

    pub fn get_last_synced_time(&self) -> &DateTime<Local> {
        &self.last_synced_time
    }

    pub fn set_pending_until(&mut self, pending_until: DateTime<Local>) {
        self.pending_until = pending_until;
        self.set_orig_status(*self.get_orig_status());
    }

    pub fn get_pending_until(&self) -> &DateTime<Local> {
        &self.pending_until
    }

    pub fn set_priority(&mut self, priority: i64) {
        self.priority = priority;
    }

    pub fn get_priority(&self) -> i64 {
        self.priority
    }

    pub fn set_create_time(&mut self, create_time: DateTime<Local>) {
        self.create_time = create_time;
    }

    pub fn get_create_time(&self) -> &DateTime<Local> {
        &self.create_time
    }

    pub fn set_start_time(&mut self, start_time: DateTime<Local>) {
        self.start_time = start_time;
        self.set_orig_status(*self.get_orig_status());
    }

    pub fn get_start_time(&self) -> &DateTime<Local> {
        &self.start_time
    }

    pub fn set_end_time_opt(&mut self, end_time_opt: Option<DateTime<Local>>) {
        self.end_time_opt = end_time_opt;
    }

    pub fn get_end_time_opt(&self) -> &Option<DateTime<Local>> {
        &self.end_time_opt
    }

    pub fn set_deadline_time_opt(
        &mut self,
        deadline_time_opt: Option<DateTime<Local>>,
    ) -> Result<(), TaskTreeError> {
        if self.repetition_interval_days_opt.is_some() && deadline_time_opt.is_some() {
            return Err(TaskTreeError::RepeatingTaskDeadline);
        }
        self.deadline_time_opt = deadline_time_opt;
        Ok(())
    }

    pub fn get_deadline_time_opt(&self) -> &Option<DateTime<Local>> {
        &self.deadline_time_opt
    }

    pub(crate) fn validate_deadline_calculations(
        task_id: Uuid,
        deadline_time_opt: Option<DateTime<Local>>,
        estimated_work_seconds: i64,
        actual_work_seconds: i64,
        field: &'static str,
    ) -> Result<(), TaskTreeError> {
        let Some(deadline) = deadline_time_opt else {
            return Ok(());
        };
        let policy = LogicalDateTimePolicy::new(DEFAULT_END_OF_DAY_OFFSET_MINUTES);
        policy
            .try_deadline_pending_limit(deadline, estimated_work_seconds)
            .map_err(|source| TaskTreeError::DeadlineCalculation {
                task_id,
                field,
                source,
            })?;
        policy
            .try_deadline_force_todo_after_start_threshold(
                deadline,
                max(0, estimated_work_seconds - actual_work_seconds),
            )
            .map_err(|source| TaskTreeError::DeadlineCalculation {
                task_id,
                field,
                source,
            })?;
        Ok(())
    }

    pub fn set_estimated_work_seconds(&mut self, estimated_work_seconds: i64) {
        self.estimated_work_seconds = estimated_work_seconds;
    }

    pub fn get_estimated_work_seconds(&self) -> i64 {
        self.estimated_work_seconds
    }

    pub fn set_actual_work_seconds(&mut self, actual_work_seconds: i64) {
        self.actual_work_seconds = actual_work_seconds;
    }

    fn mark_persistent_mutation(&mut self) {
        self.persistent_mutation_revision = self.persistent_mutation_revision.wrapping_add(1);
    }

    pub fn get_actual_work_seconds(&self) -> i64 {
        self.actual_work_seconds
    }

    pub(crate) fn duration_statistics_excluded(&self) -> bool {
        self.duration_statistics_excluded
    }

    pub fn set_repetition_interval_days_opt(
        &mut self,
        repetition_interval_days_opt: Option<i64>,
    ) -> Result<(), TaskTreeError> {
        if repetition_interval_days_opt.is_some() && self.deadline_time_opt.is_some() {
            return Err(TaskTreeError::RepeatingTaskDeadline);
        }
        self.repetition_interval_days_opt = repetition_interval_days_opt;
        if repetition_interval_days_opt.is_some() {
            self.repetition_day_start_time_opt
                .get_or_insert(DEFAULT_START_OF_DAY_TIME);
            self.repetition_start_time_opt
                .get_or_insert(self.start_time.time());
            self.repetition_deadline_time_opt
                .get_or_insert(DEFAULT_REPETITION_DEADLINE_TIME);
            self.deadline_time_opt = None;
        } else {
            self.skipped_occurrence_deadlines.clear();
            self.skip_next_occurrence = false;
            self.duration_statistics = None;
            self.repetition_duration_updates_enabled = true;
            self.repetition_day_start_time_opt = None;
            self.repetition_start_time_opt = None;
            self.repetition_deadline_time_opt = None;
        }
        Ok(())
    }

    pub(crate) fn repetition_duration_updates_enabled(&self) -> bool {
        self.repetition_duration_updates_enabled
    }

    pub(crate) fn duration_statistics(&self) -> DurationStatistics {
        self.duration_statistics
            .as_deref()
            .copied()
            .unwrap_or_default()
    }

    pub fn get_repetition_interval_days_opt(&self) -> Option<i64> {
        self.repetition_interval_days_opt
    }

    pub fn set_repetition_day_start_time_opt(
        &mut self,
        value: Option<NaiveTime>,
    ) -> Result<(), TaskTreeError> {
        validate_repetition_day_start_time(value)?;

        match (self.repetition_interval_days_opt, value) {
            (None, Some(_)) => return Err(TaskTreeError::RepetitionTemplateWithoutRepeatingTask),
            (Some(_), None) => return Err(TaskTreeError::RepeatingTaskTemplateRequired),
            _ => {}
        }
        self.repetition_day_start_time_opt = value;
        Ok(())
    }

    pub fn set_repetition_start_time_opt(
        &mut self,
        value: Option<NaiveTime>,
    ) -> Result<(), TaskTreeError> {
        match (self.repetition_interval_days_opt, value) {
            (None, Some(_)) => return Err(TaskTreeError::RepetitionTemplateWithoutRepeatingTask),
            (Some(_), None) => return Err(TaskTreeError::RepeatingTaskTemplateRequired),
            _ => {}
        }
        self.repetition_start_time_opt = value;
        Ok(())
    }

    pub fn get_repetition_day_start_time_opt(&self) -> Option<NaiveTime> {
        self.repetition_day_start_time_opt
    }

    pub fn get_repetition_start_time_opt(&self) -> Option<NaiveTime> {
        self.repetition_start_time_opt
    }

    pub fn set_repetition_deadline_time_opt(
        &mut self,
        value: Option<NaiveTime>,
    ) -> Result<(), TaskTreeError> {
        match (self.repetition_interval_days_opt, value) {
            (None, Some(_)) => return Err(TaskTreeError::RepetitionTemplateWithoutRepeatingTask),
            (Some(_), None) => return Err(TaskTreeError::RepeatingTaskTemplateRequired),
            _ => {}
        }
        self.repetition_deadline_time_opt = value;
        Ok(())
    }

    pub fn get_repetition_deadline_time_opt(&self) -> Option<NaiveTime> {
        self.repetition_deadline_time_opt
    }

    pub fn set_repetition_anchor(&mut self, repetition_anchor: RepetitionAnchor) {
        if self.repetition_anchor != repetition_anchor {
            self.skipped_occurrence_deadlines.clear();
            self.skip_next_occurrence = false;
        }
        self.repetition_anchor = repetition_anchor;
    }

    pub fn get_repetition_anchor(&self) -> RepetitionAnchor {
        self.repetition_anchor
    }

    pub(crate) fn skipped_occurrence_deadlines(&self) -> &BTreeSet<DateTime<Local>> {
        &self.skipped_occurrence_deadlines
    }

    pub(crate) fn skip_next_occurrence(&self) -> bool {
        self.skip_next_occurrence
    }

    pub fn set_days_in_advance(&mut self, days_in_advance: i64) {
        self.days_in_advance = days_in_advance;
    }

    pub fn get_days_in_advance(&self) -> i64 {
        self.days_in_advance
    }

    pub fn set_project_category_opt(&mut self, project_category_opt: Option<ProjectCategory>) {
        self.project_category_opt = project_category_opt;
    }

    pub fn get_project_category_opt(&self) -> Option<ProjectCategory> {
        self.project_category_opt
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskHandle {
    node: Node<TaskAttr>,
}

/// An owned, recursively independent view of a task subtree.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskSnapshot {
    attr: TaskAttr,
    children: Vec<Self>,
}

impl TaskSnapshot {
    pub fn attr(&self) -> &TaskAttr {
        &self.attr
    }

    pub fn name(&self) -> &str {
        self.attr.get_name()
    }

    pub fn estimated_work_seconds(&self) -> i64 {
        self.attr.get_estimated_work_seconds()
    }

    pub fn children(&self) -> &[Self] {
        &self.children
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskTreeError {
    RootOperation,
    Cycle,
    InvalidSequence,
    Borrow,
    HierarchyGrant,
    Insert,
    /// The hidden dummy root no longer has exactly one task child, or this handle is outside it.
    MissingDummyRootChild,
    DeadlineCalculation {
        task_id: Uuid,
        field: &'static str,
        source: DeadlineCalculationError,
    },
    RepeatingTaskDeadline,
    RepetitionTemplateWithoutRepeatingTask,
    DurationStatisticsWithoutRepeatingTask,
    RepetitionDurationUpdatesWithoutRepeatingTask,
    RepeatingTaskTemplateRequired,
    RepetitionDayStartNotMinuteAligned,
}

impl fmt::Display for TaskTreeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self {
            Self::RootOperation => "cannot modify the project root hierarchy",
            Self::Cycle => "cannot insert a task into its own descendant",
            Self::InvalidSequence => "sequential child range must not be empty",
            Self::Borrow => "cannot borrow task tree data",
            Self::HierarchyGrant => "cannot acquire hierarchy edit grant",
            Self::Insert => "cannot insert task subtree",
            Self::MissingDummyRootChild => {
                "task tree dummy root must have exactly one task child containing this handle"
            }
            Self::RepeatingTaskDeadline => {
                "repeating task cannot have a normal deadline"
            }
            Self::RepetitionTemplateWithoutRepeatingTask => {
                "repetition time template requires a repeating task"
            }
            Self::DurationStatisticsWithoutRepeatingTask => {
                "duration statistics require a repeating task"
            }
            Self::RepetitionDurationUpdatesWithoutRepeatingTask => {
                "repetition duration updates require a repeating task"
            }
            Self::RepetitionDayStartNotMinuteAligned => "repetition day start must be minute aligned",
            Self::RepeatingTaskTemplateRequired => {
                "repeating task requires both time templates"
            }
            Self::DeadlineCalculation {
                task_id,
                field,
                source,
            } => {
                return write!(
                    formatter,
                    "deadline calculation failed: task_id={task_id}, field={field}, operation={}: {source}",
                    source.operation()
                )
            }
        };
        formatter.write_str(reason)
    }
}

impl std::error::Error for TaskTreeError {}

impl TaskHandle {
    fn validate_deadline_calculations(
        &self,
        deadline_time_opt: Option<DateTime<Local>>,
        estimated_work_seconds: i64,
        actual_work_seconds: i64,
        field: &'static str,
    ) -> Result<(), TaskTreeError> {
        TaskAttr::validate_deadline_calculations(
            self.get_id()?,
            deadline_time_opt,
            estimated_work_seconds,
            actual_work_seconds,
            field,
        )
    }

    fn validate_current_deadline_calculations(
        &self,
        field: &'static str,
    ) -> Result<(), TaskTreeError> {
        let attr = self
            .node
            .try_borrow_data()
            .map_err(|_| TaskTreeError::Borrow)?;
        self.validate_deadline_calculations(
            *attr.get_deadline_time_opt(),
            attr.get_estimated_work_seconds(),
            attr.get_actual_work_seconds(),
            field,
        )
    }

    // dendron::Node::try_detach_insert_subtree()は木そのものを消滅させることができない仕様のようなので、
    // ダミーのルートノードを用意することで、使いたいノードが全て子ノードになるようにする
    pub fn with_identity(
        name: &str,
        id: Uuid,
        now: DateTime<Local>,
    ) -> Result<Self, TaskTreeError> {
        let dummy_attr =
            TaskAttr::with_identity(format!("dummy-for-{}", name).as_str(), Uuid::nil(), now);
        let dummy_root = Node::new_tree(dummy_attr);

        let grant = dummy_root
            .tree()
            .grant_hierarchy_edit()
            .map_err(|_| TaskTreeError::HierarchyGrant)?;
        let task_attr = TaskAttr::with_identity(name, id, now);
        dummy_root.create_as_last_child(&grant, task_attr);

        let node = dummy_root
            .first_child()
            .ok_or(TaskTreeError::MissingDummyRootChild)?;

        Ok(Self { node })
    }

    pub fn get_attr(&self) -> Result<TaskAttr, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.clone())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn parent(&self) -> Result<Option<Self>, TaskTreeError> {
        if self.node.parent() == Some(self.node.root()) {
            return Ok(None);
        }

        Ok(self.node.parent().map(|node| Self { node }))
    }

    pub fn root(&self) -> Result<Self, TaskTreeError> {
        self.get_attr()?;
        let dummy_root = self.node.root();
        let mut children = dummy_root.children();
        let task_root = children
            .next()
            .ok_or(TaskTreeError::MissingDummyRootChild)?;
        if children.next().is_some() {
            return Err(TaskTreeError::MissingDummyRootChild);
        }

        let mut ancestor = Some(self.node.clone());
        while let Some(node) = ancestor {
            if node.ptr_eq(&task_root) {
                return Ok(Self { node: task_root });
            }
            ancestor = node.parent();
        }

        Err(TaskTreeError::MissingDummyRootChild)
    }

    pub fn get_children(&self) -> Result<Vec<Self>, TaskTreeError> {
        self.get_attr()?;
        Ok(self.node.children().map(|node| Self { node }).collect())
    }

    pub(crate) fn detached_project_copy(&self) -> Result<Self, TaskTreeError> {
        let dummy = self
            .node
            .root()
            .try_clone_subtree()
            .map_err(|_| TaskTreeError::Borrow)?;
        let node = dummy
            .first_child()
            .ok_or(TaskTreeError::MissingDummyRootChild)?;
        Self { node }.root()
    }

    pub fn snapshot(&self) -> Result<TaskSnapshot, TaskTreeError> {
        Ok(TaskSnapshot {
            attr: self.get_attr()?,
            children: self
                .node
                .children()
                .map(|node| Self { node }.snapshot())
                .collect::<Result<Vec<_>, _>>()?,
        })
    }

    pub fn create_child(&self, task_attr: TaskAttr) -> Result<Self, TaskTreeError> {
        let root = self.root()?;
        root.ensure_persistent_mutation_writable()?;
        let grant = self
            .node
            .tree()
            .grant_hierarchy_edit()
            .map_err(|_| TaskTreeError::HierarchyGrant)?;
        let child_node = self.node.create_as_last_child(&grant, task_attr);
        root.mark_persistent_mutation()?;
        Ok(Self { node: child_node })
    }

    pub(crate) fn create_child_with_children(
        &self,
        parent_attr: TaskAttr,
        child_attrs: Vec<TaskAttr>,
    ) -> Result<(), TaskTreeError> {
        let root = self.root()?;
        let grant = self
            .node
            .tree()
            .grant_hierarchy_edit()
            .map_err(|_| TaskTreeError::HierarchyGrant)?;
        let mut root_attr = root
            .node
            .try_borrow_data_mut()
            .map_err(|_| TaskTreeError::Borrow)?;
        let parent = self.node.create_as_last_child(&grant, parent_attr);
        for attr in child_attrs {
            parent.create_as_last_child(&grant, attr);
        }
        root_attr.mark_persistent_mutation();
        Ok(())
    }

    // 子と親の書き込み権限・日時計算を確保してからまとめて完了を反映する。
    pub(crate) fn complete_with_parent_pending(
        &self,
        actual_work_seconds: i64,
        finished_at: DateTime<Local>,
        exclude_from_duration_statistics: bool,
        parent_pending_until: Option<DateTime<Local>>,
    ) -> Result<(), TaskTreeError> {
        self.validate_deadline_calculations(
            self.get_deadline_time_opt()?,
            self.get_estimated_work_seconds()?,
            actual_work_seconds,
            "status",
        )?;
        let parent = if parent_pending_until.is_some() {
            self.parent()?
        } else {
            None
        };
        if let Some(parent) = &parent {
            parent.validate_current_deadline_calculations("pending_until")?;
        }
        let root = self.root()?;
        let mut root_attr = if self.node.ptr_eq(&root.node)
            || parent
                .as_ref()
                .is_some_and(|parent| parent.node.ptr_eq(&root.node))
        {
            None
        } else {
            Some(
                root.node
                    .try_borrow_data_mut()
                    .map_err(|_| TaskTreeError::Borrow)?,
            )
        };
        let mut attr = self
            .node
            .try_borrow_data_mut()
            .map_err(|_| TaskTreeError::Borrow)?;
        let mut parent_attr = parent
            .as_ref()
            .map(|parent| {
                parent
                    .node
                    .try_borrow_data_mut()
                    .map_err(|_| TaskTreeError::Borrow)
            })
            .transpose()?;

        attr.set_actual_work_seconds(actual_work_seconds);
        attr.set_orig_status(Status::Done);
        attr.set_end_time_opt(Some(finished_at));
        attr.duration_statistics_excluded |= exclude_from_duration_statistics;
        if let (Some(parent_attr), Some(until)) = (&mut parent_attr, parent_pending_until) {
            parent_attr.set_orig_status(Status::Pending);
            parent_attr.set_pending_until(until);
        }
        if let Some(root_attr) = &mut root_attr {
            root_attr.mark_persistent_mutation();
        } else if let Some(parent_attr) = &mut parent_attr {
            parent_attr.mark_persistent_mutation();
        } else {
            attr.mark_persistent_mutation();
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn complete_with_next_repetition(
        &self,
        actual_work_seconds: i64,
        finished_at: DateTime<Local>,
        adjusted_parent_estimated_work_seconds: i64,
        next_task_attr: TaskAttr,
        duration_statistics: Option<DurationStatistics>,
        exclude_from_duration_statistics: bool,
        parent_pending_until: Option<DateTime<Local>>,
    ) -> Result<Self, TaskTreeError> {
        let parent = self.parent()?.ok_or(TaskTreeError::RootOperation)?;
        let root = self.root()?;
        let grant = parent
            .node
            .tree()
            .grant_hierarchy_edit()
            .map_err(|_| TaskTreeError::HierarchyGrant)?;
        let mut root_attr = if parent.node.ptr_eq(&root.node) {
            None
        } else {
            Some(
                root.node
                    .try_borrow_data_mut()
                    .map_err(|_| TaskTreeError::Borrow)?,
            )
        };
        let mut attr = self
            .node
            .try_borrow_data_mut()
            .map_err(|_| TaskTreeError::Borrow)?;
        let mut parent_attr = parent
            .node
            .try_borrow_data_mut()
            .map_err(|_| TaskTreeError::Borrow)?;

        if duration_statistics.is_some() && parent_attr.repetition_interval_days_opt.is_none() {
            return Err(TaskTreeError::DurationStatisticsWithoutRepeatingTask);
        }
        if parent_pending_until.is_some() {
            TaskAttr::validate_deadline_calculations(
                *parent_attr.get_id(),
                *parent_attr.get_deadline_time_opt(),
                adjusted_parent_estimated_work_seconds,
                parent_attr.get_actual_work_seconds(),
                "pending_until",
            )?;
        }
        let child_node = parent.node.create_as_last_child(&grant, next_task_attr);
        attr.set_actual_work_seconds(actual_work_seconds);
        attr.set_orig_status(Status::Done);
        attr.set_end_time_opt(Some(finished_at));
        attr.duration_statistics_excluded |= exclude_from_duration_statistics;
        parent_attr.skip_next_occurrence = false;
        parent_attr.set_estimated_work_seconds(adjusted_parent_estimated_work_seconds);
        if let Some(until) = parent_pending_until {
            parent_attr.set_orig_status(Status::Pending);
            parent_attr.set_pending_until(until);
        }
        if let Some(statistics) = duration_statistics {
            parent_attr.duration_statistics = Some(Box::new(statistics));
        }
        match &mut root_attr {
            Some(root_attr) => root_attr.mark_persistent_mutation(),
            None => parent_attr.mark_persistent_mutation(),
        }

        Ok(Self { node: child_node })
    }

    pub fn reparent_to(&mut self, parent_task: &Self) -> Result<(), TaskTreeError> {
        if self.node.ptr_eq(&parent_task.node)
            || parent_task
                .node
                .ancestors()
                .any(|ancestor| ancestor.ptr_eq(&self.node))
        {
            return Err(TaskTreeError::Cycle);
        }

        let source_root = self.root()?;
        let destination_root = parent_task.root()?;
        source_root.ensure_persistent_mutation_writable()?;
        if !source_root.node.ptr_eq(&destination_root.node) {
            destination_root.ensure_persistent_mutation_writable()?;
        }
        let self_grant = self
            .node
            .tree()
            .grant_hierarchy_edit()
            .map_err(|_| TaskTreeError::HierarchyGrant)?;
        let parent_task_hot: HotNode<TaskAttr> = parent_task
            .node
            .clone()
            .bundle_new_hierarchy_edit_grant()
            .map_err(|_| TaskTreeError::HierarchyGrant)?;

        self.node
            .try_detach_insert_subtree(&self_grant, InsertAs::LastChildOf(&parent_task_hot))
            .map_err(|_| TaskTreeError::Insert)?;

        source_root.mark_persistent_mutation()?;
        if !source_root.node.ptr_eq(&destination_root.node) {
            destination_root.mark_persistent_mutation()?;
        }
        Ok(())
    }

    /// Inserts a newly-created parent between this task and its current parent.
    pub fn create_parent(&mut self, task_attr: TaskAttr) -> Result<(), TaskTreeError> {
        let original_parent = self.parent()?.ok_or(TaskTreeError::RootOperation)?;
        let root = self.root()?;
        root.ensure_persistent_mutation_writable()?;
        let grant = self
            .node
            .tree()
            .grant_hierarchy_edit()
            .map_err(|_| TaskTreeError::HierarchyGrant)?;
        let new_parent_node = original_parent.node.create_as_last_child(&grant, task_attr);
        let new_parent = Self {
            node: new_parent_node,
        };
        let parent_hot = new_parent
            .node
            .clone()
            .bundle_new_hierarchy_edit_grant()
            .map_err(|_| TaskTreeError::HierarchyGrant)?;

        self.node
            .try_detach_insert_subtree(&grant, InsertAs::LastChildOf(&parent_hot))
            .map_err(|_| TaskTreeError::Insert)?;
        root.mark_persistent_mutation()?;
        Ok(())
    }

    /// Creates a chain of child tasks and returns the deepest child.
    pub fn create_sequential_children(
        &self,
        task_name: &str,
        estimated_work_seconds: i64,
        begin_index: u64,
        end_index: u64,
        task_name_suffix: &str,
        mut create_task_attr: impl FnMut(&str) -> TaskAttr,
    ) -> Result<Self, TaskTreeError> {
        if begin_index > end_index {
            return Err(TaskTreeError::InvalidSequence);
        }
        let root = self.root()?;
        root.ensure_persistent_mutation_writable()?;
        let grant = self
            .node
            .tree()
            .grant_hierarchy_edit()
            .map_err(|_| TaskTreeError::HierarchyGrant)?;
        let mut current_node = self.node.clone();

        for index in (begin_index..=end_index).rev() {
            let mut task_attr = create_task_attr(&format!("{task_name} {index}{task_name_suffix}"));
            task_attr.set_estimated_work_seconds(estimated_work_seconds);
            current_node = current_node.create_as_last_child(&grant, task_attr);
        }

        root.mark_persistent_mutation()?;
        Ok(Self { node: current_node })
    }

    pub fn get_id(&self) -> Result<Uuid, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| *attr.get_id())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_id(&mut self, id: Uuid) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.get_id() == &id {
                false
            } else {
                attr.set_id(id);
                true
            }
        })
    }

    pub(crate) fn get_persistent_mutation_revision(&self) -> Result<u64, TaskTreeError> {
        self.root()?
            .node
            .try_borrow_data()
            .map(|attr| attr.persistent_mutation_revision)
            .map_err(|_| TaskTreeError::Borrow)
    }

    fn mark_persistent_mutation(&self) -> Result<(), TaskTreeError> {
        let root = self.root()?;
        let mut attr = root
            .node
            .try_borrow_data_mut()
            .map_err(|_| TaskTreeError::Borrow)?;
        attr.mark_persistent_mutation();
        Ok(())
    }

    fn ensure_persistent_mutation_writable(&self) -> Result<(), TaskTreeError> {
        self.node
            .try_borrow_data_mut()
            .map(|_| ())
            .map_err(|_| TaskTreeError::Borrow)
    }

    fn update(&self, update: impl FnOnce(&mut TaskAttr) -> bool) -> Result<(), TaskTreeError> {
        let root = self.root()?;
        self.node
            .try_borrow_data()
            .map_err(|_| TaskTreeError::Borrow)?;
        root.ensure_persistent_mutation_writable()?;
        let changed = update(
            &mut *self
                .node
                .try_borrow_data_mut()
                .map_err(|_| TaskTreeError::Borrow)?,
        );
        if changed {
            root.mark_persistent_mutation()?;
        }
        Ok(())
    }

    pub(crate) fn set_name(&self, name: &str) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.name == name {
                false
            } else {
                attr.name = name.to_string();
                true
            }
        })
    }

    pub fn get_name(&self) -> Result<String, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_name().to_string())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn get_status(&self) -> Result<Status, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| *attr.get_status())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn get_orig_status(&self) -> Result<Status, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| *attr.get_orig_status())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_orig_status(&self, orig_status: Status) -> Result<(), TaskTreeError> {
        self.validate_current_deadline_calculations("status")?;
        self.update(|attr| {
            let before = (*attr.get_orig_status(), *attr.get_pending_until());
            attr.set_orig_status(orig_status);
            before != (*attr.get_orig_status(), *attr.get_pending_until())
        })
    }

    pub fn get_is_on_other_side(&self) -> Result<bool, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| *attr.get_is_on_other_side())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_is_on_other_side(&self, is_on_other_side: bool) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.get_is_on_other_side() == &is_on_other_side {
                false
            } else {
                attr.set_is_on_other_side(is_on_other_side);
                true
            }
        })
    }

    pub fn get_atomic(&self) -> Result<bool, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_atomic())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_atomic(&self, atomic: bool) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.get_atomic() == atomic {
                false
            } else {
                attr.set_atomic(atomic);
                true
            }
        })
    }

    pub fn get_fixed_start(&self) -> Result<bool, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_fixed_start())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub(crate) fn fixed_start_applies_to_schedule(&self) -> Result<bool, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.fixed_start_applies_to_schedule())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_fixed_start(&self, fixed_start: bool) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.get_fixed_start() == fixed_start {
                false
            } else {
                attr.set_fixed_start(fixed_start);
                true
            }
        })
    }

    // 保留の設定と取り消しで、元ステータスと時刻を一度の更新で反映する。
    pub(crate) fn set_pending_state(
        &self,
        status: Status,
        until: DateTime<Local>,
    ) -> Result<(), TaskTreeError> {
        self.validate_current_deadline_calculations("pending_until")?;
        self.update(|attr| {
            let before = (*attr.get_orig_status(), *attr.get_pending_until());
            attr.set_orig_status(status);
            attr.set_pending_until(until);
            before != (*attr.get_orig_status(), *attr.get_pending_until())
        })
    }

    pub fn set_pending_until(&self, pending_until: DateTime<Local>) -> Result<(), TaskTreeError> {
        self.validate_current_deadline_calculations("pending_until")?;
        self.update(|attr| {
            let before = *attr.get_pending_until();
            attr.set_pending_until(pending_until);
            before != *attr.get_pending_until()
        })
    }

    pub fn get_pending_until(&self) -> Result<DateTime<Local>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| *attr.get_pending_until())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn sync_clock(&self, now: DateTime<Local>) -> Result<(), TaskTreeError> {
        self.validate_current_deadline_calculations("last_synced_time")?;
        self.update(|attr| {
            let before = *attr.get_pending_until();
            attr.sync_clock(now);
            before != *attr.get_pending_until()
        })
    }

    pub fn get_last_synced_time(&self) -> Result<DateTime<Local>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| *attr.get_last_synced_time())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_priority(&self, priority: i64) -> Result<(), TaskTreeError> {
        let root = self.root()?;
        root.update(|attr| {
            if attr.get_priority() == priority {
                false
            } else {
                attr.set_priority(priority);
                true
            }
        })
    }

    pub fn get_priority(&self) -> Result<i64, TaskTreeError> {
        self.root()?
            .node
            .try_borrow_data()
            .map(|attr| attr.get_priority())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_create_time(&self, create_time: DateTime<Local>) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.get_create_time() == &create_time {
                false
            } else {
                attr.set_create_time(create_time);
                true
            }
        })
    }

    pub fn get_create_time(&self) -> Result<DateTime<Local>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| *attr.get_create_time())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_start_time(&self, start_time: DateTime<Local>) -> Result<(), TaskTreeError> {
        self.validate_current_deadline_calculations("start_time")?;
        self.update(|attr| {
            let before = (*attr.get_start_time(), *attr.get_pending_until());
            attr.set_start_time(start_time);
            before != (*attr.get_start_time(), *attr.get_pending_until())
        })
    }

    /// Sets a movable start time in one persistent mutation.
    ///
    /// A start set through the `始` command is an availability constraint, not an
    /// appointment. Updating both fields together prevents a failed second write from
    /// leaving a task with a new start time that is still fixed.
    pub fn set_flexible_start_time(
        &self,
        start_time: DateTime<Local>,
    ) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            let before = (
                *attr.get_start_time(),
                *attr.get_pending_until(),
                attr.get_fixed_start(),
            );
            attr.set_start_time(start_time);
            attr.set_fixed_start(false);
            before
                != (
                    *attr.get_start_time(),
                    *attr.get_pending_until(),
                    attr.get_fixed_start(),
                )
        })
    }

    pub fn get_start_time(&self) -> Result<DateTime<Local>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| *attr.get_start_time())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_end_time_opt(
        &self,
        end_time_opt: Option<DateTime<Local>>,
    ) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.get_end_time_opt() == &end_time_opt {
                false
            } else {
                attr.set_end_time_opt(end_time_opt);
                true
            }
        })
    }

    pub fn get_end_time_opt(&self) -> Result<Option<DateTime<Local>>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| *attr.get_end_time_opt())
            .map_err(|_| TaskTreeError::Borrow)
    }

    // Someの〆切は未完了の子孫へ伝搬し、子の〆切が親より遅くならない不変条件を維持する。
    // Noneは伝搬更新を行わない。現在のtaskの〆切を解除する場合はunset_deadline_time_optを使う。
    pub fn set_deadline_time_opt(
        &self,
        deadline_time_opt: Option<DateTime<Local>>,
    ) -> Result<(), TaskTreeError> {
        if self.is_repeating_task()? {
            if deadline_time_opt.is_some() {
                return Err(TaskTreeError::RepeatingTaskDeadline);
            }
            return Ok(());
        }
        if let Some(deadline) = deadline_time_opt {
            let attr = self
                .node
                .try_borrow_data()
                .map_err(|_| TaskTreeError::Borrow)?;
            self.validate_deadline_calculations(
                Some(deadline),
                attr.get_estimated_work_seconds(),
                attr.get_actual_work_seconds(),
                "deadline_time",
            )?;
        }
        let mut updates = Vec::new();
        self.collect_deadline_updates(deadline_time_opt, None, &mut updates)?;
        self.apply_deadline_updates(updates, "deadline_time")
    }

    fn apply_deadline_updates(
        &self,
        updates: Vec<(Node<TaskAttr>, DateTime<Local>)>,
        field: &'static str,
    ) -> Result<(), TaskTreeError> {
        self.validate_deadline_updates(&updates, field)?;
        let root = self.root()?;
        root.node
            .try_borrow_data_mut()
            .map_err(|_| TaskTreeError::Borrow)?;
        for (node, _) in &updates {
            node.try_borrow_data_mut()
                .map_err(|_| TaskTreeError::Borrow)?;
        }
        for (node, deadline) in &updates {
            node.try_borrow_data_mut()
                .map_err(|_| TaskTreeError::Borrow)?
                .set_deadline_time_opt(Some(*deadline))?;
        }
        if !updates.is_empty() {
            root.mark_persistent_mutation()?;
        }
        Ok(())
    }

    fn validate_deadline_updates(
        &self,
        updates: &[(Node<TaskAttr>, DateTime<Local>)],
        field: &'static str,
    ) -> Result<(), TaskTreeError> {
        for (node, deadline) in updates {
            let task = Self { node: node.clone() };
            let attr = node.try_borrow_data().map_err(|_| TaskTreeError::Borrow)?;
            task.validate_deadline_calculations(
                Some(*deadline),
                attr.get_estimated_work_seconds(),
                attr.get_actual_work_seconds(),
                field,
            )?;
        }
        Ok(())
    }

    fn collect_deadline_updates(
        &self,
        inherited: Option<DateTime<Local>>,
        current_deadline_override: Option<Option<DateTime<Local>>>,
        updates: &mut Vec<(Node<TaskAttr>, DateTime<Local>)>,
    ) -> Result<(), TaskTreeError> {
        let attr = self
            .node
            .try_borrow_data()
            .map_err(|_| TaskTreeError::Borrow)?;
        if attr.get_repetition_interval_days_opt().is_some() {
            drop(attr);
            for child in self.node.children() {
                Self { node: child }.collect_deadline_updates(inherited, None, updates)?;
            }
            return Ok(());
        }
        if *attr.get_status() == Status::Done {
            return Ok(());
        }
        let current = current_deadline_override.unwrap_or(*attr.get_deadline_time_opt());
        drop(attr);
        let Some(inherited) = inherited else {
            return Ok(());
        };
        let effective = current
            .map(|current| current.min(inherited))
            .unwrap_or(inherited);
        if current != Some(effective) {
            updates.push((self.node.clone(), effective));
        }
        for child in self.node.children() {
            Self { node: child }.collect_deadline_updates(Some(effective), None, updates)?;
        }
        Ok(())
    }

    pub fn unset_deadline_time_opt(&self) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.get_deadline_time_opt().is_none() {
                false
            } else {
                attr.set_deadline_time_opt(None)
                    .expect("clearing a deadline is always valid");
                true
            }
        })
    }

    pub(crate) fn reschedule_routine_occurrence(
        &self,
        deadline_time: DateTime<Local>,
        start_time: DateTime<Local>,
        pending_until: Option<DateTime<Local>>,
    ) -> Result<(), TaskTreeError> {
        if self.is_repeating_task()? {
            return Err(TaskTreeError::RepeatingTaskDeadline);
        }
        self.ensure_persistent_mutation_writable()?;
        let attr = self
            .node
            .try_borrow_data()
            .map_err(|_| TaskTreeError::Borrow)?;
        self.validate_deadline_calculations(
            Some(deadline_time),
            attr.get_estimated_work_seconds(),
            attr.get_actual_work_seconds(),
            "deadline_time",
        )?;
        let current_deadline = *attr.get_deadline_time_opt();
        drop(attr);
        let mut updates = Vec::new();
        if current_deadline != Some(deadline_time) {
            updates.push((self.node.clone(), deadline_time));
        }
        for child in self.node.children() {
            Self { node: child }.collect_deadline_updates(
                Some(deadline_time),
                None,
                &mut updates,
            )?;
        }
        self.apply_deadline_updates(updates, "deadline_time")?;
        self.update(|attr| {
            let before = (attr.orig_status, attr.start_time, attr.pending_until);
            attr.set_orig_status(Status::Todo);
            attr.set_start_time(start_time);
            if let Some(pending_until) = pending_until {
                attr.set_pending_until(pending_until);
                attr.set_orig_status(Status::Pending);
            }
            before != (attr.orig_status, attr.start_time, attr.pending_until)
        })
    }

    pub fn get_deadline_time_opt(&self) -> Result<Option<DateTime<Local>>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| *attr.get_deadline_time_opt())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_estimated_work_seconds(
        &self,
        estimated_work_seconds: i64,
    ) -> Result<(), TaskTreeError> {
        let attr = self
            .node
            .try_borrow_data()
            .map_err(|_| TaskTreeError::Borrow)?;
        self.validate_deadline_calculations(
            *attr.get_deadline_time_opt(),
            estimated_work_seconds,
            attr.get_actual_work_seconds(),
            "estimated_work_seconds",
        )?;
        drop(attr);
        self.update(|attr| {
            if attr.get_estimated_work_seconds() == estimated_work_seconds {
                false
            } else {
                attr.set_estimated_work_seconds(estimated_work_seconds);
                true
            }
        })
    }

    pub fn get_estimated_work_seconds(&self) -> Result<i64, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_estimated_work_seconds())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_actual_work_seconds(&self, actual_work_seconds: i64) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.get_actual_work_seconds() == actual_work_seconds {
                false
            } else {
                attr.set_actual_work_seconds(actual_work_seconds);
                true
            }
        })
    }

    pub(crate) fn repetition_duration_updates_enabled(&self) -> Result<bool, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.repetition_duration_updates_enabled())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub(crate) fn duration_statistics_excluded(&self) -> Result<bool, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.duration_statistics_excluded())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub(crate) fn exclude_from_duration_statistics(&self) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            let changed = !attr.duration_statistics_excluded;
            attr.duration_statistics_excluded = true;
            changed
        })
    }

    pub(crate) fn set_repetition_duration_updates_enabled(
        &self,
        enabled: bool,
    ) -> Result<(), TaskTreeError> {
        if !self.is_repeating_task()? {
            return Err(TaskTreeError::RepetitionDurationUpdatesWithoutRepeatingTask);
        }
        self.update(|attr| {
            if attr.repetition_duration_updates_enabled == enabled {
                return false;
            }
            attr.repetition_duration_updates_enabled = enabled;
            true
        })
    }

    pub(crate) fn duration_statistics(&self) -> Result<DurationStatistics, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.duration_statistics())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub(crate) fn set_duration_statistics(
        &self,
        statistics: DurationStatistics,
    ) -> Result<(), TaskTreeError> {
        if !self.is_repeating_task()? {
            return Err(TaskTreeError::DurationStatisticsWithoutRepeatingTask);
        }
        self.update(|attr| {
            if attr.duration_statistics() == statistics {
                return false;
            }
            attr.duration_statistics = (statistics.sample_size > 0).then(|| Box::new(statistics));
            true
        })
    }

    pub fn get_repetition_interval_days_opt(&self) -> Result<Option<i64>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_repetition_interval_days_opt())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn is_repeating_task(&self) -> Result<bool, TaskTreeError> {
        Ok(self.get_repetition_interval_days_opt()?.is_some())
    }

    pub fn is_schedulable_work(&self) -> Result<bool, TaskTreeError> {
        Ok(!self.is_repeating_task()?)
    }

    pub fn get_repetition_day_start_time_opt(&self) -> Result<Option<NaiveTime>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_repetition_day_start_time_opt())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn get_repetition_start_time_opt(&self) -> Result<Option<NaiveTime>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_repetition_start_time_opt())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_repetition_day_start_time_opt(
        &self,
        value: Option<NaiveTime>,
    ) -> Result<(), TaskTreeError> {
        validate_repetition_day_start_time(value)?;

        match (self.is_repeating_task()?, value) {
            (false, Some(_)) => return Err(TaskTreeError::RepetitionTemplateWithoutRepeatingTask),
            (true, None) => return Err(TaskTreeError::RepeatingTaskTemplateRequired),
            _ => {}
        }
        self.update(|attr| {
            if attr.get_repetition_day_start_time_opt() == value {
                false
            } else {
                attr.set_repetition_day_start_time_opt(value)
                    .expect("repetition template state was validated");
                true
            }
        })
    }

    pub fn set_repetition_start_time_opt(
        &self,
        value: Option<NaiveTime>,
    ) -> Result<(), TaskTreeError> {
        match (self.is_repeating_task()?, value) {
            (false, Some(_)) => return Err(TaskTreeError::RepetitionTemplateWithoutRepeatingTask),
            (true, None) => return Err(TaskTreeError::RepeatingTaskTemplateRequired),
            _ => {}
        }
        self.update(|attr| {
            if attr.get_repetition_start_time_opt() == value {
                false
            } else {
                attr.set_repetition_start_time_opt(value)
                    .expect("repetition template state was validated");
                true
            }
        })
    }

    pub fn get_repetition_deadline_time_opt(&self) -> Result<Option<NaiveTime>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_repetition_deadline_time_opt())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_repetition_deadline_time_opt(
        &self,
        value: Option<NaiveTime>,
    ) -> Result<(), TaskTreeError> {
        match (self.is_repeating_task()?, value) {
            (false, Some(_)) => return Err(TaskTreeError::RepetitionTemplateWithoutRepeatingTask),
            (true, None) => return Err(TaskTreeError::RepeatingTaskTemplateRequired),
            _ => {}
        }
        self.update(|attr| {
            if attr.get_repetition_deadline_time_opt() == value {
                false
            } else {
                attr.set_repetition_deadline_time_opt(value)
                    .expect("repetition template state was validated");
                true
            }
        })
    }

    pub fn get_inherited_repetition_interval_days_opt(&self) -> Result<Option<i64>, TaskTreeError> {
        let mut current_parent_opt = self.parent()?;

        while let Some(parent) = current_parent_opt {
            if let Some(repetition_interval_days) = parent.get_repetition_interval_days_opt()? {
                return Ok(Some(repetition_interval_days));
            }

            current_parent_opt = parent.parent()?;
        }

        Ok(None)
    }

    pub fn set_repetition_interval_days_opt(
        &self,
        repetition_interval_days_opt: Option<i64>,
    ) -> Result<(), TaskTreeError> {
        if repetition_interval_days_opt.is_some() && self.get_deadline_time_opt()?.is_some() {
            return Err(TaskTreeError::RepeatingTaskDeadline);
        }
        self.update(|attr| {
            if attr.get_repetition_interval_days_opt() == repetition_interval_days_opt {
                false
            } else {
                attr.set_repetition_interval_days_opt(repetition_interval_days_opt)
                    .expect("repeating task deadline state was validated");
                true
            }
        })
    }

    pub fn get_repetition_anchor(&self) -> Result<RepetitionAnchor, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_repetition_anchor())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_repetition_anchor(
        &self,
        repetition_anchor: RepetitionAnchor,
    ) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.get_repetition_anchor() == repetition_anchor {
                false
            } else {
                attr.set_repetition_anchor(repetition_anchor);
                true
            }
        })
    }

    pub(crate) fn skipped_occurrence_deadlines(
        &self,
    ) -> Result<BTreeSet<DateTime<Local>>, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.skipped_occurrence_deadlines.clone())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub(crate) fn skip_next_occurrence(&self) -> Result<bool, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.skip_next_occurrence)
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub(crate) fn set_occurrence_skip(
        &self,
        deadline: Option<DateTime<Local>>,
        skipped: bool,
    ) -> Result<(), TaskTreeError> {
        self.update(|attr| match deadline {
            Some(deadline) if skipped => attr.skipped_occurrence_deadlines.insert(deadline),
            Some(deadline) => attr.skipped_occurrence_deadlines.remove(&deadline),
            None => {
                let changed = attr.skip_next_occurrence != skipped;
                attr.skip_next_occurrence = skipped;
                changed
            }
        })
    }

    pub fn get_days_in_advance(&self) -> Result<i64, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_days_in_advance())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_days_in_advance(&self, days_in_advance: i64) -> Result<(), TaskTreeError> {
        self.update(|attr| {
            if attr.get_days_in_advance() == days_in_advance {
                false
            } else {
                attr.set_days_in_advance(days_in_advance);
                true
            }
        })
    }

    pub fn get_project_category_opt(&self) -> Result<Option<ProjectCategory>, TaskTreeError> {
        self.root()?
            .node
            .try_borrow_data()
            .map(|attr| attr.get_project_category_opt())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn set_project_category_opt(
        &self,
        project_category_opt: Option<ProjectCategory>,
    ) -> Result<(), TaskTreeError> {
        self.root()?.update(|attr| {
            if attr.get_project_category_opt() == project_category_opt {
                false
            } else {
                attr.set_project_category_opt(project_category_opt);
                true
            }
        })
    }

    pub fn get_actual_work_seconds(&self) -> Result<i64, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map(|attr| attr.get_actual_work_seconds())
            .map_err(|_| TaskTreeError::Borrow)
    }

    pub fn make_appointment(
        &self,
        appointment_start_time: DateTime<Local>,
    ) -> Result<(), TaskTreeError> {
        if self.is_repeating_task()? {
            return Err(TaskTreeError::RepeatingTaskDeadline);
        }
        let repeating_parent_opt = match self.parent()? {
            Some(parent) if parent.get_repetition_interval_days_opt()?.is_some() => Some(parent),
            _ => None,
        };
        let task_id = self.get_id()?;
        let estimated_work_seconds = self.get_estimated_work_seconds()?;
        let deadline_time = try_appointment_deadline(
            appointment_start_time,
            estimated_work_seconds,
        )
        .map_err(|source| TaskTreeError::DeadlineCalculation {
            task_id,
            field: match source {
                DeadlineCalculationError::DurationOutOfRange { .. } => "estimated_work_seconds",
                DeadlineCalculationError::DateTimeAdditionOutOfRange { .. }
                | DeadlineCalculationError::DateTimeOutOfRange { .. } => "appointment_start_time",
            },
            source,
        })?;

        let root = self.root()?;
        let is_done = self.get_status()? == Status::Done;
        let mut deadline_updates = Vec::new();
        // 完了済みtaskを境界としてdeadline伝搬を止める既存の不変条件を守る。
        if !is_done {
            self.validate_deadline_calculations(
                Some(deadline_time),
                estimated_work_seconds,
                self.get_actual_work_seconds()?,
                "appointment_start_time",
            )?;
            for child in self.node.children() {
                Self { node: child }.collect_deadline_updates(
                    Some(deadline_time),
                    None,
                    &mut deadline_updates,
                )?;
            }
            self.validate_deadline_updates(&deadline_updates, "deadline_time")?;
        }

        // Every borrow is checked before the first write. This makes the appointment
        // fields and descendant deadline propagation a single all-or-nothing mutation.
        root.node
            .try_borrow_data_mut()
            .map_err(|_| TaskTreeError::Borrow)?;
        if let Some(repeating_parent) = &repeating_parent_opt {
            repeating_parent
                .node
                .try_borrow_data_mut()
                .map_err(|_| TaskTreeError::Borrow)?;
        }
        self.node
            .try_borrow_data_mut()
            .map_err(|_| TaskTreeError::Borrow)?;
        for (node, _) in &deadline_updates {
            node.try_borrow_data_mut()
                .map_err(|_| TaskTreeError::Borrow)?;
        }

        for (node, deadline) in &deadline_updates {
            node.try_borrow_data_mut()
                .map_err(|_| TaskTreeError::Borrow)?
                .set_deadline_time_opt(Some(*deadline))?;
        }
        let parent_changed = if let Some(repeating_parent) = &repeating_parent_opt {
            let mut attr = repeating_parent
                .node
                .try_borrow_data_mut()
                .map_err(|_| TaskTreeError::Borrow)?;
            let changed = !attr.get_fixed_start() || !attr.get_atomic();
            attr.set_fixed_start(true);
            attr.set_atomic(true);
            changed
        } else {
            false
        };
        let mut attr = self
            .node
            .try_borrow_data_mut()
            .map_err(|_| TaskTreeError::Borrow)?;
        let before = (
            *attr.get_start_time(),
            *attr.get_pending_until(),
            *attr.get_deadline_time_opt(),
            attr.get_fixed_start(),
            attr.get_atomic(),
        );
        // 完了済みtaskは旧約実装と同じく自己deadlineを解除したままにする。
        attr.set_deadline_time_opt((!is_done).then_some(deadline_time))?;
        attr.set_start_time(appointment_start_time);
        attr.set_fixed_start(true);
        attr.set_atomic(true);
        let changed = parent_changed
            || !deadline_updates.is_empty()
            || before
                != (
                    *attr.get_start_time(),
                    *attr.get_pending_until(),
                    *attr.get_deadline_time_opt(),
                    attr.get_fixed_start(),
                    attr.get_atomic(),
                );
        drop(attr);

        if changed {
            root.mark_persistent_mutation()?;
        }
        Ok(())
    }

    pub fn num_children(&self) -> Result<usize, TaskTreeError> {
        self.node
            .try_borrow_data()
            .map_err(|_| TaskTreeError::Borrow)?;
        Ok(self.node.num_children())
    }

    pub fn has_undone_children(&self) -> Result<bool, TaskTreeError> {
        for child in self.get_children()? {
            if child.get_status()? != Status::Done {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn tree_debug_pretty_print(&self) -> Result<String, TaskTreeError> {
        self.get_attr()?;
        Ok(format!("{:?}", self.node.tree().debug_pretty_print()))
    }

    pub fn get_by_id(&self, id: Uuid) -> Result<Option<TaskHandle>, TaskTreeError> {
        let node_opt = Self::get_by_id_private(&self.node, id)?;

        Ok(node_opt.map(|node| Self { node }))
    }

    fn get_by_id_private(
        node: &Node<TaskAttr>,
        id: Uuid,
    ) -> Result<Option<Node<TaskAttr>>, TaskTreeError> {
        // ベースケース
        if node
            .try_borrow_data()
            .map_err(|_| TaskTreeError::Borrow)?
            .get_id()
            == &id
        {
            return Ok(Some(node.clone()));
        }

        // 子あり
        for child_node in node.children() {
            let child_task_found_opt = Self::get_by_id_private(&child_node, id)?;
            if child_task_found_opt.is_some() {
                return Ok(child_task_found_opt);
            }
        }

        Ok(None)
    }

    pub fn all_sibling_tasks_are_all_done(&self) -> Result<bool, TaskTreeError> {
        let mut ans = true;

        for sibling_node in self.node.siblings() {
            if sibling_node.ptr_eq(&self.node) {
                continue;
            }
            if sibling_node
                .try_borrow_data()
                .map_err(|_| TaskTreeError::Borrow)?
                .get_status()
                != &Status::Done
            {
                ans = false;
                break;
            }
        }

        Ok(ans)
    }

    // 親のタスクを考慮せずに、そのタスク単体で見た時に最速で着手できる時刻
    pub fn first_available_time(&self) -> Result<DateTime<Local>, TaskTreeError> {
        let dt_cand = if self.get_orig_status()? == Status::Pending {
            vec![self.get_start_time()?, self.get_pending_until()?]
        } else {
            vec![self.get_start_time()?]
        };

        // 1要素以上ありNoneになり得ないのでunwrap()してよい
        Ok(*dt_cand.iter().max().unwrap())
    }

    // 親を辿って、Todoのタスクを全て返す
    // タプルの1つ目は最速でTodo化するタイミング
    // ただし、〆切を守れるように、pending_untilよりも〆切を優先する
    pub fn list_all_parent_tasks_with_first_available_time(
        &self,
    ) -> Result<Vec<(DateTime<Local>, TaskHandle)>, TaskTreeError> {
        let mut ans: Vec<(DateTime<Local>, TaskHandle)> = vec![];
        let mut child_task_first_available_time: DateTime<Local> =
            DateTime::<Local>::MIN_UTC.into();

        // Phase1 子→親に辿って仮のfirst_available_timeを決定する
        //   max(子の最速着手時間 + 子の見積もり時間, 親のstart_time) = 親の最速着手時間

        // Phase2 〆切に対してオーバーしている時間を計算し、逆に親→子の順に時間を修正する

        // ここからPhase1: 子→親に辿って仮のfirst_available_timeを決定する
        let mut task_opt = Some(self.clone());
        while let Some(task) = task_opt {
            let first_available_time = task.first_available_time()?;
            let task_first_available_time =
                max(child_task_first_available_time, first_available_time);

            child_task_first_available_time = task_first_available_time
                + Duration::seconds(max(
                    0,
                    task.get_estimated_work_seconds()? - task.get_actual_work_seconds()?,
                ));

            let tpl = (task_first_available_time, task.clone());
            ans.push(tpl);

            // 再代入
            task_opt = task.parent()?;
        }

        // ここからPhase2: 〆切に対してオーバーしている時間を計算し、逆に親→子の順に時間を修正する

        // 親のfirst_available_timeは〆切を考慮済みなので、それを子でも考慮するために一時保存する
        // 別のメソッドでset_deadline_time()する際に各タスクの見積もりまで考慮して設定するのは、見積もりを変えるたびにdeadline_timeを設定し直さなければいけないため複雑になる
        // そのため、このメソッド内で行う
        let mut parent_required_start_time_for_deadline = DateTime::<Local>::MAX_UTC.into();

        for (rough_first_available_time, task) in ans.iter_mut().rev() {
            // 親から引き継いだ〆切か、自分の〆切のうち早いほう
            let mut required_start_time_for_deadline = parent_required_start_time_for_deadline;
            if let Some(deadline_time) = task.get_deadline_time_opt()? {
                if deadline_time < required_start_time_for_deadline {
                    required_start_time_for_deadline = deadline_time;
                }
            }

            let lateness_duration = *rough_first_available_time
                + Duration::seconds(max(
                    0,
                    task.get_estimated_work_seconds()? - task.get_actual_work_seconds()?,
                ))
                - required_start_time_for_deadline;

            if lateness_duration >= Duration::seconds(0) {
                *rough_first_available_time -= lateness_duration;
                parent_required_start_time_for_deadline = *rough_first_available_time;
            }
        }

        let mut child_task_finish_time: DateTime<Local> = DateTime::<Local>::MIN_UTC.into();
        for (first_available_time, task) in ans.iter_mut() {
            let earliest_time_for_task = min(*first_available_time, task.first_available_time()?);
            *first_available_time = max(earliest_time_for_task, child_task_finish_time);
            child_task_finish_time = *first_available_time
                + Duration::seconds(max(
                    0,
                    task.get_estimated_work_seconds()? - task.get_actual_work_seconds()?,
                ));
        }

        Ok(ans)
    }
}

#[cfg(test)]
mod checked_deadline_calculation_tests {
    use super::*;

    #[test]
    fn set_deadline_time_optは日時下限超過時に属性とrevisionを変更しない() {
        let now = Local::now();
        let task_id = Uuid::new_v4();
        let task = TaskHandle::with_identity("日時境界", task_id, now).unwrap();
        let original_deadline = task.get_deadline_time_opt().unwrap();
        let original_revision = task.get_persistent_mutation_revision().unwrap();
        let deadline: DateTime<Local> = DateTime::<Local>::MIN_UTC.into();

        let actual = task.set_deadline_time_opt(Some(deadline));

        assert!(matches!(
            actual,
            Err(TaskTreeError::DeadlineCalculation {
                task_id: error_task_id,
                field: "deadline_time",
                source: DeadlineCalculationError::DateTimeOutOfRange {
                    operation: "deadline_pending_limit",
                    ..
                },
            }) if error_task_id == task_id
        ));
        assert_eq!(task.get_deadline_time_opt().unwrap(), original_deadline);
        assert_eq!(
            task.get_persistent_mutation_revision().unwrap(),
            original_revision
        );
    }

    #[test]
    fn set_deadline_time_optは計算不能な子孫を特定し全deadlineとrevisionを変更しない() {
        let now = Local::now();
        let parent = TaskHandle::with_identity("親", Uuid::new_v4(), now).unwrap();
        let child_id = Uuid::new_v4();
        let mut child_attr = TaskAttr::with_identity("子", child_id, now);
        child_attr.set_estimated_work_seconds(i64::MAX);
        let child = parent.create_child(child_attr).unwrap();
        let revision = parent.get_persistent_mutation_revision().unwrap();
        let deadline = now + Duration::days(1);

        let actual = parent.set_deadline_time_opt(Some(deadline));

        assert!(matches!(
            actual,
            Err(TaskTreeError::DeadlineCalculation {
                task_id: error_task_id,
                field: "deadline_time",
                source: DeadlineCalculationError::DurationOutOfRange {
                    operation: "deadline_pending_limit",
                    ..
                },
            }) if error_task_id == child_id
        ));
        assert_eq!(parent.get_deadline_time_opt().unwrap(), None);
        assert_eq!(child.get_deadline_time_opt().unwrap(), None);
        assert_eq!(parent.get_persistent_mutation_revision().unwrap(), revision);
    }

    #[test]
    fn make_appointmentはduration範囲外の受理済み見積をerrorにし属性とrevisionを変更しない() {
        let now = Local::now();
        let task_id = Uuid::new_v4();
        let task = TaskHandle::with_identity("予約対象", task_id, now).unwrap();
        task.set_estimated_work_seconds(i64::MAX).unwrap();
        let original = task.get_attr().unwrap();
        let revision = task.get_persistent_mutation_revision().unwrap();

        let actual = task.make_appointment(now);

        assert!(matches!(
            actual,
            Err(TaskTreeError::DeadlineCalculation {
                task_id: error_task_id,
                field: "estimated_work_seconds",
                source: DeadlineCalculationError::DurationOutOfRange {
                    operation: "appointment_deadline",
                    ..
                },
            }) if error_task_id == task_id
        ));
        let observed = task.get_attr().unwrap();
        assert_eq!(observed.get_start_time(), original.get_start_time());
        assert_eq!(
            observed.get_deadline_time_opt(),
            original.get_deadline_time_opt()
        );
        assert_eq!(observed.get_fixed_start(), original.get_fixed_start());
        assert_eq!(task.get_persistent_mutation_revision().unwrap(), revision);
    }

    #[test]
    fn make_appointmentは日時加算範囲外をerrorにし属性とrevisionを変更しない() {
        let now = Local::now();
        let task_id = Uuid::new_v4();
        let task = TaskHandle::with_identity("予約対象", task_id, now).unwrap();
        task.set_estimated_work_seconds(60).unwrap();
        let original = task.get_attr().unwrap();
        let revision = task.get_persistent_mutation_revision().unwrap();
        let appointment_start_time: DateTime<Local> = DateTime::<Local>::MAX_UTC.into();

        let actual = task.make_appointment(appointment_start_time);

        assert!(matches!(
            actual,
            Err(TaskTreeError::DeadlineCalculation {
                task_id: error_task_id,
                field: "appointment_start_time",
                source,
            }) if error_task_id == task_id
                && source.operation() == "appointment_deadline"
                && source.reason() == "datetime addition is outside the supported range"
        ));
        let observed = task.get_attr().unwrap();
        assert_eq!(observed.get_start_time(), original.get_start_time());
        assert_eq!(
            observed.get_deadline_time_opt(),
            original.get_deadline_time_opt()
        );
        assert_eq!(observed.get_fixed_start(), original.get_fixed_start());
        assert_eq!(task.get_persistent_mutation_revision().unwrap(), revision);
    }

    #[test]
    fn make_appointmentは計算不能な子孫を特定し全属性とrevisionを変更しない() {
        let now = Local::now();
        let parent_id = Uuid::new_v4();
        let parent = TaskHandle::with_identity("親", parent_id, now).unwrap();
        let child_id = Uuid::new_v4();
        let mut child_attr = TaskAttr::with_identity("子", child_id, now);
        child_attr.set_estimated_work_seconds(i64::MAX);
        let child = parent.create_child(child_attr).unwrap();
        let parent_original = parent.get_attr().unwrap();
        let child_original = child.get_attr().unwrap();
        let revision = parent.get_persistent_mutation_revision().unwrap();

        let actual = parent.make_appointment(now);

        assert!(matches!(
            actual,
            Err(TaskTreeError::DeadlineCalculation {
                task_id: error_task_id,
                field: "deadline_time",
                source: DeadlineCalculationError::DurationOutOfRange { .. },
            }) if error_task_id == child_id
        ));
        assert_eq!(parent.get_attr().unwrap(), parent_original);
        assert_eq!(child.get_attr().unwrap(), child_original);
        assert_eq!(parent.get_persistent_mutation_revision().unwrap(), revision);
    }
}

#[cfg(test)]
include!("task_tests.rs");
