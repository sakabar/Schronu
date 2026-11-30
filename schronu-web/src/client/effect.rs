use crate::{
    CompleteSessionRequest, CreateTaskRequest, DeferTaskRequest, ListAllTasksRequest,
    ListCompletedTasksRequest, ListTasksRequest, RecordSessionRequest,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClientEffect {
    None,
    Bootstrap {
        request_id: u64,
    },
    ListTasks {
        request_id: u64,
        request: ListTasksRequest,
    },
    ListCompletedTasks {
        request_id: u64,
        request: ListCompletedTasksRequest,
    },
    ListAllTasks {
        request_id: u64,
        request: ListAllTasksRequest,
    },
    LoadBand {
        request_id: u64,
    },
    RhoHistory {
        request_id: u64,
        request: ListCompletedTasksRequest,
    },
    AutoSession {
        request_id: u64,
        max_minutes: Option<i64>,
    },
    CreateTask {
        request_id: u64,
        request: CreateTaskRequest,
    },
    SetRepetitionSkip {
        request_id: u64,
        request: crate::RepetitionSkipRequest,
    },
    DeferTask {
        request_id: u64,
        request: DeferTaskRequest,
    },
    RecordSession {
        request_id: u64,
        request: RecordSessionRequest,
    },
    CompleteWorkSlice {
        request_id: u64,
        request: RecordSessionRequest,
    },
    CompleteSession {
        request_id: u64,
        request: CompleteSessionRequest,
    },
}
