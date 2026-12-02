use crate::{
    web_error_codes, AllTaskPage, CompleteSessionRequest, CompleteSessionResponse,
    CompletedTaskReport, CreateTaskRequest, CreateTaskResult, DeferTaskRequest,
    ListAllTasksRequest, ListCompletedTasksRequest, ListTasksRequest, LoadData, OfflineBundle,
    OfflineOperation, RecordSessionRequest, RecordSessionResult, RetryAdvice, ScheduledTaskRow,
    ServerSnapshot, SessionTask, WebError, WebSuccess,
};
use schronu_shared::rho::RhoHistory;
use std::sync::mpsc;
use std::thread;
use tokio::sync::oneshot;

const WEB_WORKER_STACK_SIZE_BYTES: usize = 32 * 1024 * 1024;

pub trait WebOperations: 'static {
    fn prepare_offline(
        &mut self,
        _active_task_ids: Vec<String>,
    ) -> Result<OfflineBundle, WebError> {
        Err(unavailable_error())
    }
    fn sync_offline_operation(&mut self, _request: OfflineOperation) -> Result<(), WebError> {
        Err(unavailable_error())
    }
    fn set_repetition_skip(
        &mut self,
        _request: crate::RepetitionSkipRequest,
    ) -> Result<ServerSnapshot, WebError> {
        Err(unavailable_error())
    }
    fn create_task(
        &mut self,
        _request: CreateTaskRequest,
    ) -> Result<WebSuccess<CreateTaskResult>, WebError> {
        unreachable!("create_task is not implemented by this test operation")
    }
    fn resolve_obsidian_search_uri(&mut self, _task_id: String) -> Result<String, WebError> {
        unreachable!("resolve_obsidian_search_uri is not implemented by this test operation")
    }
    fn bootstrap(&mut self) -> Result<ServerSnapshot, WebError>;
    fn resolve_task_link(&mut self, _task_id: String) -> Result<Option<String>, WebError> {
        unreachable!("resolve_task_link is not implemented by this test operation")
    }
    fn list_tasks(
        &mut self,
        request: ListTasksRequest,
    ) -> Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError>;
    fn list_completed_tasks(
        &mut self,
        request: ListCompletedTasksRequest,
    ) -> Result<WebSuccess<CompletedTaskReport>, WebError>;
    fn rho_history(&mut self, _request: ListCompletedTasksRequest) -> Result<RhoHistory, WebError> {
        Err(unavailable_error())
    }
    fn list_all_tasks(
        &mut self,
        request: ListAllTasksRequest,
    ) -> Result<WebSuccess<AllTaskPage>, WebError>;
    fn load_band(&mut self) -> Result<WebSuccess<LoadData>, WebError> {
        unreachable!("load_band is not implemented by this test operation")
    }
    fn auto_session(
        &mut self,
        max_minutes: Option<i64>,
    ) -> Result<WebSuccess<Option<SessionTask>>, WebError>;
    fn defer_task(&mut self, request: DeferTaskRequest) -> Result<ServerSnapshot, WebError>;
    fn record_session(
        &mut self,
        request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebError>;
    fn complete_work_slice(
        &mut self,
        _request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebError> {
        unreachable!("complete_work_slice is not implemented by this test operation")
    }
    fn complete_session(
        &mut self,
        request: CompleteSessionRequest,
    ) -> Result<CompleteSessionResponse, WebError>;
}

#[derive(Clone, Debug)]
pub struct WebWorkerHandle {
    commands: mpsc::Sender<WebWorkerCommand>,
}

enum WebWorkerCommand {
    PrepareOffline {
        active_task_ids: Vec<String>,
        response: oneshot::Sender<Result<OfflineBundle, WebError>>,
    },
    SyncOffline {
        request: OfflineOperation,
        response: oneshot::Sender<Result<(), WebError>>,
    },
    SetRepetitionSkip {
        request: crate::RepetitionSkipRequest,
        response: oneshot::Sender<Result<ServerSnapshot, WebError>>,
    },
    CreateTask {
        request: CreateTaskRequest,
        response: oneshot::Sender<Result<WebSuccess<CreateTaskResult>, WebError>>,
    },
    Bootstrap {
        response: oneshot::Sender<Result<ServerSnapshot, WebError>>,
    },
    ResolveObsidianSearchUri {
        task_id: String,
        response: oneshot::Sender<Result<String, WebError>>,
    },
    ResolveTaskLink {
        task_id: String,
        response: oneshot::Sender<Result<Option<String>, WebError>>,
    },
    ListTasks {
        request: ListTasksRequest,
        response: oneshot::Sender<Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError>>,
    },
    ListCompletedTasks {
        request: ListCompletedTasksRequest,
        response: oneshot::Sender<Result<WebSuccess<CompletedTaskReport>, WebError>>,
    },
    RhoHistory {
        request: ListCompletedTasksRequest,
        response: oneshot::Sender<Result<RhoHistory, WebError>>,
    },
    ListAllTasks {
        request: ListAllTasksRequest,
        response: oneshot::Sender<Result<WebSuccess<AllTaskPage>, WebError>>,
    },
    LoadBand {
        response: oneshot::Sender<Result<WebSuccess<LoadData>, WebError>>,
    },
    AutoSession {
        max_minutes: Option<i64>,
        response: oneshot::Sender<Result<WebSuccess<Option<SessionTask>>, WebError>>,
    },
    DeferTask {
        request: DeferTaskRequest,
        response: oneshot::Sender<Result<ServerSnapshot, WebError>>,
    },
    RecordSession {
        request: RecordSessionRequest,
        response: oneshot::Sender<Result<WebSuccess<RecordSessionResult>, WebError>>,
    },
    CompleteWorkSlice {
        request: RecordSessionRequest,
        response: oneshot::Sender<Result<WebSuccess<RecordSessionResult>, WebError>>,
    },
    CompleteSession {
        request: CompleteSessionRequest,
        response: oneshot::Sender<Result<CompleteSessionResponse, WebError>>,
    },
}

impl WebWorkerHandle {
    pub async fn prepare_offline(
        &self,
        active_task_ids: Vec<String>,
    ) -> Result<OfflineBundle, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::PrepareOffline {
                active_task_ids,
                response,
            })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn sync_offline_operation(&self, request: OfflineOperation) -> Result<(), WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::SyncOffline { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn set_repetition_skip(
        &self,
        request: crate::RepetitionSkipRequest,
    ) -> Result<ServerSnapshot, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::SetRepetitionSkip { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn create_task(
        &self,
        request: CreateTaskRequest,
    ) -> Result<WebSuccess<CreateTaskResult>, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::CreateTask { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub fn spawn<F, O>(factory: F) -> Self
    where
        F: FnOnce() -> O + Send + 'static,
        O: WebOperations,
    {
        let (commands, receiver) = mpsc::channel();
        thread::Builder::new()
            .name("schronu-web-operations".to_owned())
            .stack_size(WEB_WORKER_STACK_SIZE_BYTES)
            .spawn(move || run_worker(factory(), receiver))
            .expect("Web worker thread must start");
        Self { commands }
    }

    pub async fn bootstrap(&self) -> Result<ServerSnapshot, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::Bootstrap { response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn resolve_obsidian_search_uri(&self, task_id: String) -> Result<String, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::ResolveObsidianSearchUri { task_id, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn resolve_task_link(&self, task_id: String) -> Result<Option<String>, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::ResolveTaskLink { task_id, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn list_tasks(
        &self,
        request: ListTasksRequest,
    ) -> Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::ListTasks { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn list_completed_tasks(
        &self,
        request: ListCompletedTasksRequest,
    ) -> Result<WebSuccess<CompletedTaskReport>, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::ListCompletedTasks { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn rho_history(
        &self,
        request: ListCompletedTasksRequest,
    ) -> Result<RhoHistory, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::RhoHistory { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn list_all_tasks(
        &self,
        request: ListAllTasksRequest,
    ) -> Result<WebSuccess<AllTaskPage>, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::ListAllTasks { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn load_band(&self) -> Result<WebSuccess<LoadData>, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::LoadBand { response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn auto_session(
        &self,
        max_minutes: Option<i64>,
    ) -> Result<WebSuccess<Option<SessionTask>>, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::AutoSession {
                max_minutes,
                response,
            })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn defer_task(&self, request: DeferTaskRequest) -> Result<ServerSnapshot, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::DeferTask { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn record_session(
        &self,
        request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::RecordSession { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn complete_session(
        &self,
        request: CompleteSessionRequest,
    ) -> Result<CompleteSessionResponse, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::CompleteSession { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }

    pub async fn complete_work_slice(
        &self,
        request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebError> {
        let (response, receiver) = oneshot::channel();
        self.commands
            .send(WebWorkerCommand::CompleteWorkSlice { request, response })
            .map_err(|_| unavailable_error())?;
        receiver.await.map_err(|_| unavailable_error())?
    }
}

fn run_worker<O: WebOperations>(mut operations: O, receiver: mpsc::Receiver<WebWorkerCommand>) {
    while let Ok(command) = receiver.recv() {
        match command {
            WebWorkerCommand::PrepareOffline {
                active_task_ids,
                response,
            } => {
                let _ = response.send(operations.prepare_offline(active_task_ids));
            }
            WebWorkerCommand::SyncOffline { request, response } => {
                let _ = response.send(operations.sync_offline_operation(request));
            }
            WebWorkerCommand::SetRepetitionSkip { request, response } => {
                let _ = response.send(operations.set_repetition_skip(request));
            }
            WebWorkerCommand::CreateTask { request, response } => {
                let _ = response.send(operations.create_task(request));
            }
            WebWorkerCommand::Bootstrap { response } => {
                let _ = response.send(operations.bootstrap());
            }
            WebWorkerCommand::ResolveObsidianSearchUri { task_id, response } => {
                let _ = response.send(operations.resolve_obsidian_search_uri(task_id));
            }
            WebWorkerCommand::ResolveTaskLink { task_id, response } => {
                let _ = response.send(operations.resolve_task_link(task_id));
            }
            WebWorkerCommand::ListTasks { request, response } => {
                let _ = response.send(operations.list_tasks(request));
            }
            WebWorkerCommand::ListCompletedTasks { request, response } => {
                let _ = response.send(operations.list_completed_tasks(request));
            }
            WebWorkerCommand::RhoHistory { request, response } => {
                let _ = response.send(operations.rho_history(request));
            }
            WebWorkerCommand::ListAllTasks { request, response } => {
                let _ = response.send(operations.list_all_tasks(request));
            }
            WebWorkerCommand::LoadBand { response } => {
                let _ = response.send(operations.load_band());
            }
            WebWorkerCommand::AutoSession {
                max_minutes,
                response,
            } => {
                let _ = response.send(operations.auto_session(max_minutes));
            }
            WebWorkerCommand::DeferTask { request, response } => {
                let _ = response.send(operations.defer_task(request));
            }
            WebWorkerCommand::RecordSession { request, response } => {
                let _ = response.send(operations.record_session(request));
            }
            WebWorkerCommand::CompleteWorkSlice { request, response } => {
                let _ = response.send(operations.complete_work_slice(request));
            }
            WebWorkerCommand::CompleteSession { request, response } => {
                let _ = response.send(operations.complete_session(request));
            }
        }
    }
}

fn unavailable_error() -> WebError {
    WebError {
        code: web_error_codes::WORKER_UNAVAILABLE.to_owned(),
        message: "Web操作を処理できません。時間をおいて再試行してください。".to_owned(),
        retry_advice: RetryAdvice::Retry,
        current_actual_work_seconds: None,
    }
}
