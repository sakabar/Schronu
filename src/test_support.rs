use crate::application::interface::{
    BusyTimeSlotLoadError, BusyTimeSlotRegistrationError, FreeTimeManagerTrait,
    ProjectRegistrationError, TaskRepositoryError, TaskRepositoryOperation,
    TaskRepositorySaveFailureDisposition, TaskRepositoryTrait,
};
use crate::entity::task::{TaskAttr, TaskHandle, TaskTreeError};
use chrono::{DateTime, Local, TimeZone, Weekday};
use std::cell::Cell;
use std::fmt::Write as _;
use uuid::Uuid;

const TASK_ID_NAMESPACE: u128 = 0xffff_ffff_ffff_ffff_0000_0000_0000_0000;

pub(crate) fn weekly_busy_time_slots_yaml<'a>(
    slots_for_day: impl Fn(Weekday) -> &'a [(&'a str, i64)],
) -> String {
    let mut yaml = String::from("days_of_week:\n");
    for day in [
        Weekday::Mon,
        Weekday::Tue,
        Weekday::Wed,
        Weekday::Thu,
        Weekday::Fri,
        Weekday::Sat,
        Weekday::Sun,
    ] {
        write!(yaml, "  - day_of_week: {day:?}\n    busy_time_slots:").unwrap();
        let slots = slots_for_day(day);
        if slots.is_empty() {
            yaml.push_str(" []\n");
        } else {
            yaml.push('\n');
            for (start, minutes) in slots {
                writeln!(
                    yaml,
                    "      - start_time: '{start}'\n        duration_minutes: {minutes}\n        name: weekly unavailable interval"
                )
                .unwrap();
            }
        }
    }
    yaml
}

fn next_task_id() -> Uuid {
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQUENCE: AtomicU64 = AtomicU64::new(1);
    Uuid::from_u128(TASK_ID_NAMESPACE | u128::from(SEQUENCE.fetch_add(1, Ordering::Relaxed)))
}

fn task_time() -> DateTime<Local> {
    Local.with_ymd_and_hms(2100, 1, 1, 0, 0, 0).unwrap()
}

pub(crate) fn new_task_attr(name: &str) -> TaskAttr {
    new_task_attr_at(name, task_time())
}

pub(crate) fn new_task_attr_at(name: &str, now: DateTime<Local>) -> TaskAttr {
    TaskAttr::with_identity(name, next_task_id(), now)
}

pub(crate) fn new_task_handle(name: &str) -> Result<TaskHandle, TaskTreeError> {
    new_task_handle_at(name, task_time())
}

pub(crate) fn new_task_handle_at(
    name: &str,
    now: DateTime<Local>,
) -> Result<TaskHandle, TaskTreeError> {
    TaskHandle::with_identity(name, next_task_id(), now)
}

pub(crate) struct TestTaskRepository {
    projects: Vec<TaskHandle>,
    now: DateTime<Local>,
    highest_priority_leaf_task_id: Option<Uuid>,
    get_by_id_count: Cell<usize>,
    save_count: Cell<usize>,
    registration_error: Option<ProjectRegistrationError>,
    save_failure_disposition: Cell<Option<TaskRepositorySaveFailureDisposition>>,
}

impl TestTaskRepository {
    pub(crate) fn new(projects: Vec<TaskHandle>, now: DateTime<Local>) -> Self {
        Self {
            projects,
            now,
            highest_priority_leaf_task_id: None,
            get_by_id_count: Cell::new(0),
            save_count: Cell::new(0),
            registration_error: None,
            save_failure_disposition: Cell::new(None),
        }
    }

    pub(crate) fn projects(&self) -> &[TaskHandle] {
        &self.projects
    }

    pub(crate) fn save_count(&self) -> usize {
        self.save_count.get()
    }

    pub(crate) fn get_by_id_count(&self) -> usize {
        self.get_by_id_count.get()
    }

    pub(crate) fn reset_get_by_id_count(&self) {
        self.get_by_id_count.set(0);
    }

    pub(crate) fn set_highest_priority_leaf_task_id(&mut self, task_id: Option<Uuid>) {
        self.highest_priority_leaf_task_id = task_id;
    }

    pub(crate) fn highest_priority_leaf_task_id(&self) -> Option<Uuid> {
        self.highest_priority_leaf_task_id
    }

    pub(crate) fn set_registration_error(&mut self, error: ProjectRegistrationError) {
        self.registration_error = Some(error);
    }

    pub(crate) fn set_save_failure_disposition(
        &self,
        disposition: TaskRepositorySaveFailureDisposition,
    ) {
        self.save_failure_disposition.set(Some(disposition));
    }
}

impl TaskRepositoryTrait for TestTaskRepository {
    fn get_project_storage_dir_name(&self) -> &str {
        "unused"
    }

    fn get_all_projects(&self) -> Vec<&TaskHandle> {
        self.projects.iter().collect()
    }

    fn load(&mut self) -> Result<(), TaskRepositoryError> {
        Ok(())
    }

    fn save(&self) -> Result<(), TaskRepositoryError> {
        self.save_count.set(self.save_count.get() + 1);
        if let Some(disposition) = self.save_failure_disposition.get() {
            let source = std::io::Error::other("test save failure");
            return Err(match disposition {
                TaskRepositorySaveFailureDisposition::Retryable => {
                    TaskRepositoryError::retryable_save(source)
                }
                TaskRepositorySaveFailureDisposition::StateUncertain => {
                    TaskRepositoryError::new(TaskRepositoryOperation::Save, source)
                }
            });
        }
        Ok(())
    }

    fn sync_clock(&mut self, now: DateTime<Local>) -> Result<(), TaskTreeError> {
        self.now = now;
        for project in &self.projects {
            project.sync_clock(now)?;
        }
        Ok(())
    }

    fn get_last_synced_time(&self) -> DateTime<Local> {
        self.now
    }

    fn get_highest_priority_project(&mut self) -> Option<&TaskHandle> {
        self.projects.first()
    }

    fn get_highest_priority_leaf_task_id(
        &mut self,
        _excluded_task_ids: &[Uuid],
    ) -> Result<Option<Uuid>, TaskTreeError> {
        Ok(self.highest_priority_leaf_task_id)
    }

    fn get_defer_candidate_leaf_task_id(
        &mut self,
        _recent_threshold: DateTime<Local>,
        _excluded_task_ids: &[Uuid],
    ) -> Result<Option<Uuid>, TaskTreeError> {
        Ok(None)
    }

    fn get_by_id(&self, id: Uuid) -> Result<Option<TaskHandle>, TaskTreeError> {
        self.get_by_id_count.set(self.get_by_id_count.get() + 1);
        for task in &self.projects {
            if let Some(found) = task.get_by_id(id)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    fn start_new_project(&mut self, root_task: TaskHandle) -> Result<(), ProjectRegistrationError> {
        if let Some(error) = self.registration_error.clone() {
            return Err(error);
        }
        self.projects.push(root_task);
        Ok(())
    }
}

pub(crate) struct TestFreeTimeManager {
    daily_free_minutes: i64,
    blocked_interval: Option<(DateTime<Local>, DateTime<Local>)>,
}

impl TestFreeTimeManager {
    pub(crate) fn new(daily_free_minutes: i64) -> Self {
        Self {
            daily_free_minutes,
            blocked_interval: None,
        }
    }

    pub(crate) fn with_blocked_interval(
        daily_free_minutes: i64,
        start: DateTime<Local>,
        end: DateTime<Local>,
    ) -> Self {
        Self {
            daily_free_minutes,
            blocked_interval: Some((start, end)),
        }
    }
}

impl FreeTimeManagerTrait for TestFreeTimeManager {
    fn get_free_minutes(&mut self, start: &DateTime<Local>, end: &DateTime<Local>) -> i64 {
        let duration_minutes = (*end - *start).num_minutes().max(0);
        if duration_minutes >= 12 * 60 {
            return self.daily_free_minutes;
        }

        let blocked_minutes = self
            .blocked_interval
            .map(|(blocked_start, blocked_end)| {
                let overlap_start = (*start).max(blocked_start);
                let overlap_end = (*end).min(blocked_end);
                (overlap_end - overlap_start).num_minutes().max(0)
            })
            .unwrap_or(0);
        duration_minutes - blocked_minutes
    }

    fn get_busy_minutes(&mut self, start: &DateTime<Local>, end: &DateTime<Local>) -> i64 {
        (*end - *start).num_minutes() - self.get_free_minutes(start, end)
    }

    fn register_busy_time_slot(
        &mut self,
        _start: &DateTime<Local>,
        _end: &DateTime<Local>,
    ) -> Result<(), BusyTimeSlotRegistrationError> {
        Ok(())
    }

    fn load_busy_time_slots_from_file(
        &mut self,
        _busy_time_slots_file_path: &str,
    ) -> Result<(), BusyTimeSlotLoadError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_fixtureのuuidは専用名前空間で一意に採番する() {
        let first = next_task_id();
        let second = next_task_id();

        assert_eq!(first.as_u128() & TASK_ID_NAMESPACE, TASK_ID_NAMESPACE);
        assert_eq!(second.as_u128() & TASK_ID_NAMESPACE, TASK_ID_NAMESPACE);
        assert_ne!(first, second);
    }
}
