#![cfg(feature = "server")]

use super::effect_dispatcher::{
    execute_effect, execute_tracked_effect, normalize_endpoint_result, ClientResponse, WebGateway,
};
use crate::client::state::{ClientEffect, ServerFailure};
use crate::{
    AllTaskPage, CompleteSessionRequest, CompleteSessionResponse, CompletedTaskReport,
    DeferTaskRequest, ListAllTasksRequest, ListCompletedTasksRequest, ListTasksRequest,
    RecordSessionRequest, RecordSessionResult, RetryAdvice, ScheduledTaskRow, ServerSnapshot,
    SessionTask, WebError, WebSuccess,
};
use dioxus::prelude::ServerFnError;
use std::cell::RefCell;

#[test]
fn gatewayはopaqueなall_task_cursorを保持する() {
    let gateway = FakeGateway::default();
    let response = futures::executor::block_on(gateway.list_all_tasks(ListAllTasksRequest {
        cursor: Some("opaque".to_owned()),
    }))
    .unwrap()
    .unwrap();

    assert_eq!(response.data.rows, Vec::new());
    assert_eq!(
        *gateway.calls.borrow(),
        ["list_all:Some(\"opaque\")".to_owned()]
    );
}

#[test]
fn 時間指定effectは分数をendpointへ渡す() {
    let gateway = FakeGateway::default();
    futures::executor::block_on(execute_effect(
        &gateway,
        ClientEffect::AutoSession {
            request_id: 1,
            max_minutes: Some(30),
        },
    ));
    assert_eq!(*gateway.calls.borrow(), ["auto:Some(30)".to_owned()]);
}

#[test]
fn 九effectはrequest_idとpayloadを保持して各endpointを1回だけ呼ぶ() {
    let gateway = FakeGateway::default();
    let request = RecordSessionRequest {
        task_id: "task".to_owned(),
        started_at_epoch_ms: 1,
        ended_at_epoch_ms: None,
        expected_actual_work_seconds: 2,
    };
    let complete_request = CompleteSessionRequest {
        task_id: request.task_id.clone(),
        started_at_epoch_ms: request.started_at_epoch_ms,
        ended_at_epoch_ms: request.ended_at_epoch_ms,
        expected_actual_work_seconds: request.expected_actual_work_seconds,
        record_elapsed_seconds: true,
    };
    let responses = futures::executor::block_on(async {
        vec![
            execute_effect(&gateway, ClientEffect::Bootstrap { request_id: 10 }).await,
            execute_effect(
                &gateway,
                ClientEffect::ListTasks {
                    request_id: 11,
                    request: ListTasksRequest {
                        logical_date: "2026-09-05".to_owned(),
                    },
                },
            )
            .await,
            execute_effect(
                &gateway,
                ClientEffect::ListCompletedTasks {
                    request_id: 17,
                    request: ListCompletedTasksRequest {
                        logical_date: "2026-09-04".to_owned(),
                    },
                },
            )
            .await,
            execute_effect(
                &gateway,
                ClientEffect::ListAllTasks {
                    request_id: 16,
                    request: ListAllTasksRequest {
                        cursor: Some("opaque".to_owned()),
                    },
                },
            )
            .await,
            execute_effect(
                &gateway,
                ClientEffect::AutoSession {
                    request_id: 12,
                    max_minutes: None,
                },
            )
            .await,
            execute_effect(
                &gateway,
                ClientEffect::DeferTask {
                    request_id: 13,
                    request: DeferTaskRequest {
                        task_id: "task".to_owned(),
                        selected_logical_date: "2026-09-05".to_owned(),
                        expected_plan: crate::DeferPlan {
                            mode: crate::DeferMode::Normal,
                            requested_pending_until_epoch_ms: 1_000,
                            effective_pending_until_epoch_ms: None,
                            repetition_interval_days: None,
                        },
                    },
                },
            )
            .await,
            execute_effect(
                &gateway,
                ClientEffect::RecordSession {
                    request_id: 14,
                    request: request.clone(),
                },
            )
            .await,
            execute_effect(
                &gateway,
                ClientEffect::CompleteSession {
                    request_id: 15,
                    request: complete_request,
                },
            )
            .await,
        ]
    });

    assert!(matches!(
        responses[0],
        Some(ClientResponse::Bootstrap { request_id: 10, .. })
    ));
    assert!(matches!(
        &responses[1],
        Some(ClientResponse::ListTasks { request_id: 11, requested_date, .. })
            if requested_date == "2026-09-05"
    ));
    assert!(matches!(
        responses[2],
        Some(ClientResponse::ListCompletedTasks {
            request_id: 17,
            ref requested_date,
            ..
        }) if requested_date == "2026-09-04"
    ));
    assert!(matches!(
        responses[3],
        Some(ClientResponse::ListAllTasks {
            request_id: 16,
            request: ListAllTasksRequest { ref cursor },
            ..
        }) if cursor.as_deref() == Some("opaque")
    ));
    assert!(matches!(
        responses[4],
        Some(ClientResponse::AutoSession { request_id: 12, .. })
    ));
    assert!(matches!(
        responses[5],
        Some(ClientResponse::DeferTask { request_id: 13, .. })
    ));
    assert!(matches!(
        responses[6],
        Some(ClientResponse::RecordSession { request_id: 14, .. })
    ));
    assert!(matches!(
        responses[7],
        Some(ClientResponse::CompleteSession { request_id: 15, .. })
    ));
    assert_eq!(
        gateway.calls.borrow().as_slice(),
        [
            "bootstrap",
            "list:2026-09-05",
            "list_completed:2026-09-04",
            "list_all:Some(\"opaque\")",
            "auto:None",
            "defer:task",
            "record:task",
            "complete:task:true"
        ]
    );
    assert_eq!(
        futures::executor::block_on(execute_effect(&gateway, ClientEffect::None)),
        None
    );
    assert_eq!(gateway.calls.borrow().len(), 8);
}

#[test]
fn 計測破棄完了effectは記録方針falseをgatewayへ保持する() {
    let gateway = FakeGateway::default();
    let response = futures::executor::block_on(execute_effect(
        &gateway,
        ClientEffect::CompleteSession {
            request_id: 15,
            request: CompleteSessionRequest {
                task_id: "task".to_owned(),
                started_at_epoch_ms: i64::MAX,
                ended_at_epoch_ms: None,
                expected_actual_work_seconds: 2,
                record_elapsed_seconds: false,
            },
        },
    ));

    assert!(matches!(
        response,
        Some(ClientResponse::CompleteSession { request_id: 15, .. })
    ));
    assert_eq!(gateway.calls.borrow().as_slice(), ["complete:task:false"]);
}

#[test]
fn endpointのouter失敗はsafe_transportへ変換しinner_errorは保持する() {
    let operation_error = WebError {
        code: "sentinel".to_owned(),
        message: "safe".to_owned(),
        retry_advice: RetryAdvice::ManualCheck,
        current_actual_work_seconds: None,
    };
    assert_eq!(
        normalize_endpoint_result::<ServerSnapshot>(Ok(Err(operation_error.clone()))),
        Err(ServerFailure::Operation(operation_error))
    );
    assert_eq!(
        normalize_endpoint_result::<ServerSnapshot>(Err(ServerFnError::new(
            "secret transport detail"
        ))),
        Err(ServerFailure::Transport("transport".to_owned()))
    );
}

#[test]
fn tracked_effectは全応答経路を待機状態で囲みnoneでは変更しない() {
    for outcome in [
        BootstrapOutcome::Success,
        BootstrapOutcome::OperationFailure,
        BootstrapOutcome::TransportFailure,
    ] {
        let gateway = BootstrapGateway { outcome };
        let mut pending_changes = Vec::new();

        let response = futures::executor::block_on(execute_tracked_effect(
            &gateway,
            ClientEffect::Bootstrap { request_id: 1 },
            |pending| pending_changes.push(pending),
        ));

        assert!(matches!(response, Some(ClientResponse::Bootstrap { .. })));
        assert_eq!(pending_changes, [true, false]);
    }

    let gateway = BootstrapGateway {
        outcome: BootstrapOutcome::Success,
    };
    let mut pending_changes = Vec::new();
    assert_eq!(
        futures::executor::block_on(execute_tracked_effect(
            &gateway,
            ClientEffect::None,
            |pending| pending_changes.push(pending),
        )),
        None
    );
    assert!(pending_changes.is_empty());
}

#[derive(Clone, Copy)]
enum BootstrapOutcome {
    Success,
    OperationFailure,
    TransportFailure,
}

struct BootstrapGateway {
    outcome: BootstrapOutcome,
}

impl WebGateway for BootstrapGateway {
    async fn bootstrap(&self) -> Result<Result<ServerSnapshot, WebError>, ServerFnError> {
        match self.outcome {
            BootstrapOutcome::Success => Ok(Ok(snapshot())),
            BootstrapOutcome::OperationFailure => Ok(Err(WebError {
                code: "sentinel".to_owned(),
                message: "safe".to_owned(),
                retry_advice: RetryAdvice::Retry,
                current_actual_work_seconds: None,
            })),
            BootstrapOutcome::TransportFailure => Err(ServerFnError::new("transport")),
        }
    }

    async fn list_tasks(
        &self,
        _request: ListTasksRequest,
    ) -> Result<Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError>, ServerFnError> {
        unreachable!("bootstrap test gateway")
    }

    async fn list_completed_tasks(
        &self,
        _request: ListCompletedTasksRequest,
    ) -> Result<Result<WebSuccess<CompletedTaskReport>, WebError>, ServerFnError> {
        unreachable!("bootstrap test gateway")
    }

    async fn auto_session(
        &self,
        _max_minutes: Option<i64>,
    ) -> Result<Result<WebSuccess<Option<SessionTask>>, WebError>, ServerFnError> {
        unreachable!("bootstrap test gateway")
    }

    async fn list_all_tasks(
        &self,
        _request: ListAllTasksRequest,
    ) -> Result<Result<WebSuccess<AllTaskPage>, WebError>, ServerFnError> {
        unreachable!("bootstrap test gateway")
    }

    async fn defer_task(
        &self,
        _request: crate::DeferTaskRequest,
    ) -> Result<Result<ServerSnapshot, WebError>, ServerFnError> {
        unreachable!("bootstrap test gateway")
    }

    async fn record_session(
        &self,
        _request: RecordSessionRequest,
    ) -> Result<Result<WebSuccess<RecordSessionResult>, WebError>, ServerFnError> {
        unreachable!("bootstrap test gateway")
    }

    async fn complete_session(
        &self,
        _request: CompleteSessionRequest,
    ) -> Result<Result<CompleteSessionResponse, WebError>, ServerFnError> {
        unreachable!("bootstrap test gateway")
    }
}

#[derive(Default)]
struct FakeGateway {
    calls: RefCell<Vec<String>>,
}

impl WebGateway for FakeGateway {
    async fn set_repetition_skip(
        &self,
        request: crate::RepetitionSkipRequest,
    ) -> Result<Result<ServerSnapshot, WebError>, ServerFnError> {
        self.calls.borrow_mut().push(format!(
            "skip:{}:{:?}:{:?}:{}",
            request.source_task_id,
            request.deadline_epoch_ms,
            request.expected_generation_token,
            request.skipped
        ));
        Ok(Ok(snapshot()))
    }

    async fn bootstrap(&self) -> Result<Result<ServerSnapshot, WebError>, ServerFnError> {
        self.calls.borrow_mut().push("bootstrap".to_owned());
        Ok(Ok(snapshot()))
    }

    async fn list_tasks(
        &self,
        request: ListTasksRequest,
    ) -> Result<Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError>, ServerFnError> {
        self.calls
            .borrow_mut()
            .push(format!("list:{}", request.logical_date));
        Ok(Ok(WebSuccess {
            snapshot: snapshot(),
            data: Vec::new(),
        }))
    }

    async fn list_completed_tasks(
        &self,
        request: ListCompletedTasksRequest,
    ) -> Result<Result<WebSuccess<CompletedTaskReport>, WebError>, ServerFnError> {
        self.calls
            .borrow_mut()
            .push(format!("list_completed:{}", request.logical_date));
        Ok(Ok(WebSuccess {
            snapshot: snapshot(),
            data: CompletedTaskReport {
                rows: Vec::new(),
                in_progress_actual_work_seconds: None,
                total_actual_work_seconds: 0,
                available_seconds: 0,
                recorded_percentage: None,
            },
        }))
    }

    async fn auto_session(
        &self,
        max_minutes: Option<i64>,
    ) -> Result<Result<WebSuccess<Option<SessionTask>>, WebError>, ServerFnError> {
        self.calls
            .borrow_mut()
            .push(format!("auto:{max_minutes:?}"));
        Ok(Ok(WebSuccess {
            snapshot: snapshot(),
            data: None,
        }))
    }

    async fn list_all_tasks(
        &self,
        request: ListAllTasksRequest,
    ) -> Result<Result<WebSuccess<AllTaskPage>, WebError>, ServerFnError> {
        self.calls
            .borrow_mut()
            .push(format!("list_all:{:?}", request.cursor));
        Ok(Ok(WebSuccess {
            snapshot: snapshot(),
            data: AllTaskPage {
                rows: Vec::new(),
                next_cursor: None,
            },
        }))
    }

    async fn defer_task(
        &self,
        request: crate::DeferTaskRequest,
    ) -> Result<Result<ServerSnapshot, WebError>, ServerFnError> {
        self.calls
            .borrow_mut()
            .push(format!("defer:{}", request.task_id));
        Ok(Ok(snapshot()))
    }

    async fn record_session(
        &self,
        request: RecordSessionRequest,
    ) -> Result<Result<WebSuccess<RecordSessionResult>, WebError>, ServerFnError> {
        self.calls
            .borrow_mut()
            .push(format!("record:{}", request.task_id));
        Ok(Ok(WebSuccess {
            snapshot: snapshot(),
            data: RecordSessionResult {
                actual_work_seconds: 2,
            },
        }))
    }

    async fn complete_session(
        &self,
        request: CompleteSessionRequest,
    ) -> Result<Result<CompleteSessionResponse, WebError>, ServerFnError> {
        self.calls.borrow_mut().push(format!(
            "complete:{}:{}",
            request.task_id, request.record_elapsed_seconds
        ));
        Ok(Ok(WebSuccess {
            snapshot: snapshot(),
            data: None,
        }))
    }
}

fn snapshot() -> ServerSnapshot {
    ServerSnapshot {
        start_of_day_minutes: 360,
        observed_at_epoch_ms: 1,
        logical_date: "2026-09-05".to_owned(),
        buffer_seconds: 2,
    }
}

#[test]
fn repetition_skip_effect_preserves_request_and_response_identity() {
    let gateway = FakeGateway::default();
    let request = crate::RepetitionSkipRequest {
        source_task_id: "recurrence-source".to_owned(),
        deadline_epoch_ms: None,
        expected_first_deadline_epoch_ms: Some(123),
        expected_generation_token: Some("generation-token".to_owned()),
        skipped: true,
    };
    let response = futures::executor::block_on(execute_effect(
        &gateway,
        ClientEffect::SetRepetitionSkip {
            request_id: 42,
            request,
        },
    ));
    assert_eq!(
        response,
        Some(ClientResponse::SetRepetitionSkip {
            request_id: 42,
            result: Ok(snapshot())
        })
    );
    assert_eq!(
        *gateway.calls.borrow(),
        ["skip:recurrence-source:None:Some(\"generation-token\"):true"]
    );
}
