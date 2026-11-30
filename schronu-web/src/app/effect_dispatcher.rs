use crate::client::state::{ClientEffect, ServerFailure};
#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
use crate::client::{state::ClientState, work_sessions::KeyValueStorage};
use crate::{
    AllTaskPage, CompleteSessionRequest, CompleteSessionResponse, CompletedTaskReport,
    CreateTaskRequest, CreateTaskResult, DeferTaskRequest, ListAllTasksRequest,
    ListCompletedTasksRequest, ListTasksRequest, LoadData, RecordSessionRequest,
    RecordSessionResult, ScheduledTaskRow, ServerSnapshot, SessionTask, WebError, WebSuccess,
};
use dioxus::prelude::ServerFnError;
use schronu_shared::rho::RhoHistory;

pub(crate) trait WebGateway {
    async fn set_repetition_skip(
        &self,
        _request: crate::RepetitionSkipRequest,
    ) -> Result<Result<ServerSnapshot, WebError>, ServerFnError> {
        unreachable!("set_repetition_skip is not implemented by this test gateway")
    }
    async fn create_task(
        &self,
        _request: CreateTaskRequest,
    ) -> Result<Result<WebSuccess<CreateTaskResult>, WebError>, ServerFnError> {
        unreachable!("create_task is not implemented by this test gateway")
    }
    async fn bootstrap(&self) -> Result<Result<ServerSnapshot, WebError>, ServerFnError>;

    async fn list_tasks(
        &self,
        request: ListTasksRequest,
    ) -> Result<Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError>, ServerFnError>;

    async fn list_completed_tasks(
        &self,
        request: ListCompletedTasksRequest,
    ) -> Result<Result<WebSuccess<CompletedTaskReport>, WebError>, ServerFnError>;

    async fn list_all_tasks(
        &self,
        request: ListAllTasksRequest,
    ) -> Result<Result<WebSuccess<AllTaskPage>, WebError>, ServerFnError>;

    async fn load_band(&self) -> Result<Result<WebSuccess<LoadData>, WebError>, ServerFnError> {
        unreachable!("load_band is not implemented by this test gateway")
    }

    async fn rho_history(
        &self,
        _request: ListCompletedTasksRequest,
    ) -> Result<Result<RhoHistory, WebError>, ServerFnError> {
        unreachable!("rho_history is not implemented by this test gateway")
    }

    async fn auto_session(
        &self,
        max_minutes: Option<i64>,
    ) -> Result<Result<WebSuccess<Option<SessionTask>>, WebError>, ServerFnError>;

    async fn defer_task(
        &self,
        request: DeferTaskRequest,
    ) -> Result<Result<ServerSnapshot, WebError>, ServerFnError>;

    async fn record_session(
        &self,
        request: RecordSessionRequest,
    ) -> Result<Result<WebSuccess<RecordSessionResult>, WebError>, ServerFnError>;

    async fn complete_work_slice(
        &self,
        _request: RecordSessionRequest,
    ) -> Result<Result<WebSuccess<RecordSessionResult>, WebError>, ServerFnError> {
        unreachable!("complete_work_slice is not implemented by this test gateway")
    }

    async fn complete_session(
        &self,
        request: CompleteSessionRequest,
    ) -> Result<Result<CompleteSessionResponse, WebError>, ServerFnError>;
}

#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub(crate) struct ServerFunctionGateway;

#[cfg(all(feature = "web", target_arch = "wasm32"))]
impl WebGateway for ServerFunctionGateway {
    async fn set_repetition_skip(
        &self,
        request: crate::RepetitionSkipRequest,
    ) -> Result<Result<ServerSnapshot, WebError>, ServerFnError> {
        super::set_repetition_skip(request).await
    }
    async fn create_task(
        &self,
        request: CreateTaskRequest,
    ) -> Result<Result<WebSuccess<CreateTaskResult>, WebError>, ServerFnError> {
        super::create_task(request).await
    }
    async fn bootstrap(&self) -> Result<Result<ServerSnapshot, WebError>, ServerFnError> {
        super::bootstrap().await
    }

    async fn list_tasks(
        &self,
        request: ListTasksRequest,
    ) -> Result<Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError>, ServerFnError> {
        super::list_tasks(request).await
    }

    async fn list_completed_tasks(
        &self,
        request: ListCompletedTasksRequest,
    ) -> Result<Result<WebSuccess<CompletedTaskReport>, WebError>, ServerFnError> {
        super::list_completed_tasks(request).await
    }

    async fn list_all_tasks(
        &self,
        request: ListAllTasksRequest,
    ) -> Result<Result<WebSuccess<AllTaskPage>, WebError>, ServerFnError> {
        super::list_all_tasks(request).await
    }

    async fn load_band(&self) -> Result<Result<WebSuccess<LoadData>, WebError>, ServerFnError> {
        super::load_band().await
    }

    async fn rho_history(
        &self,
        request: ListCompletedTasksRequest,
    ) -> Result<Result<RhoHistory, WebError>, ServerFnError> {
        super::web_endpoint::rho_history(request).await
    }

    async fn auto_session(
        &self,
        max_minutes: Option<i64>,
    ) -> Result<Result<WebSuccess<Option<SessionTask>>, WebError>, ServerFnError> {
        super::auto_session(max_minutes).await
    }

    async fn defer_task(
        &self,
        request: DeferTaskRequest,
    ) -> Result<Result<ServerSnapshot, WebError>, ServerFnError> {
        super::defer_task(request).await
    }

    async fn record_session(
        &self,
        request: RecordSessionRequest,
    ) -> Result<Result<WebSuccess<RecordSessionResult>, WebError>, ServerFnError> {
        super::record_session(request).await
    }

    async fn complete_work_slice(
        &self,
        request: RecordSessionRequest,
    ) -> Result<Result<WebSuccess<RecordSessionResult>, WebError>, ServerFnError> {
        super::complete_work_slice(request).await
    }

    async fn complete_session(
        &self,
        request: CompleteSessionRequest,
    ) -> Result<Result<CompleteSessionResponse, WebError>, ServerFnError> {
        super::complete_session(request).await
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum ClientResponse {
    SetRepetitionSkip {
        request_id: u64,
        result: Result<ServerSnapshot, ServerFailure>,
    },
    CreateTask {
        request_id: u64,
        result: Result<WebSuccess<CreateTaskResult>, ServerFailure>,
    },
    Bootstrap {
        request_id: u64,
        result: Result<ServerSnapshot, ServerFailure>,
    },
    ListTasks {
        request_id: u64,
        requested_date: String,
        result: Result<WebSuccess<Vec<ScheduledTaskRow>>, ServerFailure>,
    },
    ListCompletedTasks {
        request_id: u64,
        requested_date: String,
        result: Result<WebSuccess<CompletedTaskReport>, ServerFailure>,
    },
    ListAllTasks {
        request_id: u64,
        request: ListAllTasksRequest,
        result: Result<WebSuccess<AllTaskPage>, ServerFailure>,
    },
    LoadBand {
        request_id: u64,
        result: Result<WebSuccess<LoadData>, ServerFailure>,
    },
    RhoHistory {
        request_id: u64,
        result: Result<RhoHistory, ServerFailure>,
    },
    AutoSession {
        request_id: u64,
        result: Result<WebSuccess<Option<SessionTask>>, ServerFailure>,
    },
    DeferTask {
        request_id: u64,
        result: Result<ServerSnapshot, ServerFailure>,
    },
    RecordSession {
        request_id: u64,
        result: Result<WebSuccess<RecordSessionResult>, ServerFailure>,
    },
    CompleteWorkSlice {
        request_id: u64,
        result: Result<WebSuccess<RecordSessionResult>, ServerFailure>,
    },
    CompleteSession {
        request_id: u64,
        result: Result<CompleteSessionResponse, ServerFailure>,
    },
}

pub(crate) async fn execute_effect<G: WebGateway>(
    gateway: &G,
    effect: ClientEffect,
) -> Option<ClientResponse> {
    match effect {
        ClientEffect::None => None,
        ClientEffect::CreateTask {
            request_id,
            request,
        } => Some(ClientResponse::CreateTask {
            request_id,
            result: normalize_endpoint_result(gateway.create_task(request).await),
        }),
        ClientEffect::Bootstrap { request_id } => Some(ClientResponse::Bootstrap {
            request_id,
            result: normalize_endpoint_result(gateway.bootstrap().await),
        }),
        ClientEffect::ListTasks {
            request_id,
            request,
        } => {
            let requested_date = request.logical_date.clone();
            Some(ClientResponse::ListTasks {
                request_id,
                requested_date,
                result: normalize_endpoint_result(gateway.list_tasks(request).await),
            })
        }
        ClientEffect::ListCompletedTasks {
            request_id,
            request,
        } => {
            let requested_date = request.logical_date.clone();
            Some(ClientResponse::ListCompletedTasks {
                request_id,
                requested_date,
                result: normalize_endpoint_result(gateway.list_completed_tasks(request).await),
            })
        }
        ClientEffect::ListAllTasks {
            request_id,
            request,
        } => Some(ClientResponse::ListAllTasks {
            request_id,
            request: request.clone(),
            result: normalize_endpoint_result(gateway.list_all_tasks(request).await),
        }),
        ClientEffect::LoadBand { request_id } => Some(ClientResponse::LoadBand {
            request_id,
            result: normalize_endpoint_result(gateway.load_band().await),
        }),
        ClientEffect::RhoHistory {
            request_id,
            request,
        } => Some(ClientResponse::RhoHistory {
            request_id,
            result: normalize_endpoint_result(gateway.rho_history(request).await),
        }),
        ClientEffect::AutoSession {
            request_id,
            max_minutes,
        } => Some(ClientResponse::AutoSession {
            request_id,
            result: normalize_endpoint_result(gateway.auto_session(max_minutes).await),
        }),
        ClientEffect::SetRepetitionSkip {
            request_id,
            request,
        } => Some(ClientResponse::SetRepetitionSkip {
            request_id,
            result: normalize_endpoint_result(gateway.set_repetition_skip(request).await),
        }),
        ClientEffect::DeferTask {
            request_id,
            request,
        } => Some(ClientResponse::DeferTask {
            request_id,
            result: normalize_endpoint_result(gateway.defer_task(request).await),
        }),
        ClientEffect::RecordSession {
            request_id,
            request,
        } => Some(ClientResponse::RecordSession {
            request_id,
            result: normalize_endpoint_result(gateway.record_session(request).await),
        }),
        ClientEffect::CompleteWorkSlice {
            request_id,
            request,
        } => Some(ClientResponse::CompleteWorkSlice {
            request_id,
            result: normalize_endpoint_result(gateway.complete_work_slice(request).await),
        }),
        ClientEffect::CompleteSession {
            request_id,
            request,
        } => Some(ClientResponse::CompleteSession {
            request_id,
            result: normalize_endpoint_result(gateway.complete_session(request).await),
        }),
    }
}

pub(crate) async fn execute_tracked_effect<G, F>(
    gateway: &G,
    effect: ClientEffect,
    mut on_pending_change: F,
) -> Option<ClientResponse>
where
    G: WebGateway,
    F: FnMut(bool),
{
    if effect == ClientEffect::None {
        return None;
    }
    on_pending_change(true);
    let response = execute_effect(gateway, effect).await;
    on_pending_change(false);
    response
}

#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
pub(crate) fn apply_response<S: KeyValueStorage>(
    state: &mut ClientState,
    storage: &S,
    response: ClientResponse,
    background_list: bool,
) -> ClientEffect {
    match response {
        ClientResponse::CreateTask { request_id, result } => {
            state.apply_create_task_result(storage, request_id, result)
        }
        ClientResponse::Bootstrap { request_id, result } => {
            state.apply_bootstrap_result(request_id, result)
        }
        ClientResponse::ListTasks {
            request_id,
            requested_date,
            result,
        } => {
            if background_list {
                state.apply_background_list_result(request_id, &requested_date, result)
            } else {
                state.apply_list_result(request_id, &requested_date, result)
            }
        }
        ClientResponse::ListCompletedTasks {
            request_id,
            requested_date,
            result,
        } => {
            if background_list {
                state.apply_background_completed_list_result(request_id, &requested_date, result)
            } else {
                state.apply_completed_list_result(request_id, &requested_date, result)
            }
        }
        ClientResponse::ListAllTasks {
            request_id,
            request,
            result,
        } => state.apply_all_tasks_result(request_id, request, result),
        ClientResponse::LoadBand { request_id, result } => {
            state.apply_load_band_result(request_id, result)
        }
        ClientResponse::RhoHistory { request_id, result } => {
            state.apply_rho_history_result(request_id, result);
            ClientEffect::None
        }
        ClientResponse::AutoSession { request_id, result } => {
            state.apply_auto_session_result(storage, request_id, result)
        }
        ClientResponse::SetRepetitionSkip { request_id, result } => {
            state.apply_repetition_skip_result(storage, request_id, result)
        }
        ClientResponse::DeferTask { request_id, result } => {
            state.apply_defer_task_result(storage, request_id, result)
        }
        ClientResponse::RecordSession { request_id, result } => {
            state.apply_record_result(storage, request_id, result)
        }
        ClientResponse::CompleteWorkSlice { request_id, result } => {
            state.apply_record_result(storage, request_id, result)
        }
        ClientResponse::CompleteSession { request_id, result } => {
            state.apply_complete_result(storage, request_id, result)
        }
    }
}

pub(crate) fn normalize_endpoint_result<T>(
    result: Result<Result<T, WebError>, ServerFnError>,
) -> Result<T, ServerFailure> {
    match result {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(ServerFailure::Operation(error)),
        Err(_) => Err(ServerFailure::Transport("transport".to_owned())),
    }
}
