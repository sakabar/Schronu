//! 予定生成に必要な参照だけを公開し、試算用の木からは保存処理を呼べないようにする。
use super::interface::TaskRepositoryTrait;
use crate::entity::task::{TaskHandle, TaskTreeError};
use chrono::{DateTime, Local};
use std::collections::HashMap;
use uuid::Uuid;

pub(crate) trait ScheduleSource {
    fn datetime_policy(&self) -> crate::entity::datetime::LogicalDateTimePolicy;
    fn roots(&self) -> Vec<&TaskHandle>;
    fn now(&self) -> DateTime<Local>;
    fn lookup_task(&self, id: Uuid) -> Result<Option<TaskHandle>, TaskTreeError>;
}

impl<R: TaskRepositoryTrait + ?Sized> ScheduleSource for R {
    fn datetime_policy(&self) -> crate::entity::datetime::LogicalDateTimePolicy {
        TaskRepositoryTrait::logical_date_time_policy(self)
    }
    fn roots(&self) -> Vec<&TaskHandle> {
        self.get_all_projects()
    }
    fn now(&self) -> DateTime<Local> {
        self.get_last_synced_time()
    }
    fn lookup_task(&self, id: Uuid) -> Result<Option<TaskHandle>, TaskTreeError> {
        self.get_by_id(id)
    }
}

pub(crate) struct Simulation {
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    roots: Vec<TaskHandle>,
    tasks: HashMap<Uuid, TaskHandle>,
    now: DateTime<Local>,
}

impl Simulation {
    pub(crate) fn new(source: &dyn TaskRepositoryTrait) -> Result<Self, TaskTreeError> {
        let roots = source
            .get_all_projects()
            .into_iter()
            .map(TaskHandle::detached_project_copy)
            .collect::<Result<Vec<_>, _>>()?;
        let mut tasks = HashMap::new();
        let mut stack = roots.clone();
        while let Some(task) = stack.pop() {
            stack.extend(task.get_children()?);
            tasks.insert(task.get_id()?, task);
        }
        Ok(Self {
            policy: source.logical_date_time_policy(),
            roots,
            tasks,
            now: source.get_last_synced_time(),
        })
    }
}

impl ScheduleSource for Simulation {
    fn datetime_policy(&self) -> crate::entity::datetime::LogicalDateTimePolicy {
        self.policy
    }
    fn roots(&self) -> Vec<&TaskHandle> {
        self.roots.iter().collect()
    }
    fn now(&self) -> DateTime<Local> {
        self.now
    }
    fn lookup_task(&self, id: Uuid) -> Result<Option<TaskHandle>, TaskTreeError> {
        Ok(self.tasks.get(&id).cloned())
    }
}
