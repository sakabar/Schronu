//! Give each MCP transaction its configured calendar without changing repository ownership.
use crate::application::interface::{
    ProjectRegistrationError, RepositoryReloadOutcome, TaskRepositoryError, TaskRepositoryTrait,
};
use crate::entity::datetime::LogicalDateTimePolicy;
use crate::entity::task::{TaskHandle, TaskTreeError};
use chrono::{DateTime, Local};
use uuid::Uuid;

pub(super) struct ConfiguredRepository<'a, R: ?Sized> {
    inner: &'a mut R,
    policy: LogicalDateTimePolicy,
}

impl<'a, R: TaskRepositoryTrait + ?Sized> ConfiguredRepository<'a, R> {
    pub(super) fn new(inner: &'a mut R, policy: LogicalDateTimePolicy) -> Self {
        Self { inner, policy }
    }
}

impl<R: TaskRepositoryTrait + ?Sized> TaskRepositoryTrait for ConfiguredRepository<'_, R> {
    fn logical_date_time_policy(&self) -> LogicalDateTimePolicy {
        self.policy
    }
    fn get_project_storage_dir_name(&self) -> &str {
        self.inner.get_project_storage_dir_name()
    }
    fn get_all_projects(&self) -> Vec<&TaskHandle> {
        self.inner.get_all_projects()
    }
    fn repository_revision(&self) -> Option<Uuid> {
        self.inner.repository_revision()
    }
    fn load(&mut self) -> Result<(), TaskRepositoryError> {
        self.inner.load()
    }
    fn reload_if_changed(
        &mut self,
        now: DateTime<Local>,
    ) -> Result<RepositoryReloadOutcome, TaskRepositoryError> {
        self.inner.reload_if_changed(now)
    }
    fn has_pending_changes(&self) -> Result<bool, TaskTreeError> {
        self.inner.has_pending_changes()
    }
    fn save(&self) -> Result<(), TaskRepositoryError> {
        self.inner.save()
    }
    fn sync_clock(&mut self, now: DateTime<Local>) -> Result<(), TaskTreeError> {
        self.inner.sync_clock(now)
    }
    fn get_last_synced_time(&self) -> DateTime<Local> {
        self.inner.get_last_synced_time()
    }
    fn get_highest_priority_project(&mut self) -> Option<&TaskHandle> {
        self.inner.get_highest_priority_project()
    }
    fn get_highest_priority_leaf_task_id(
        &mut self,
        excluded: &[Uuid],
    ) -> Result<Option<Uuid>, TaskTreeError> {
        self.inner.get_highest_priority_leaf_task_id(excluded)
    }
    fn get_defer_candidate_leaf_task_id(
        &mut self,
        recent: DateTime<Local>,
        excluded: &[Uuid],
    ) -> Result<Option<Uuid>, TaskTreeError> {
        self.inner
            .get_defer_candidate_leaf_task_id(recent, excluded)
    }
    fn get_by_id(&self, id: Uuid) -> Result<Option<TaskHandle>, TaskTreeError> {
        self.inner.get_by_id(id)
    }
    fn start_new_project(&mut self, root: TaskHandle) -> Result<(), ProjectRegistrationError> {
        self.inner.start_new_project(root)
    }
}
