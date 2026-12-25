use crate::{
    AllTaskPage, CompleteSessionRequest, CompleteSessionResponse, CompletedTaskReport,
    CreateTaskRequest, CreateTaskResult, DeferTaskRequest, ListAllTasksRequest,
    ListCompletedTasksRequest, ListTasksRequest, LoadData, OfflineBundle, OfflineOperation,
    RecordSessionRequest, RecordSessionResult, ScheduledTaskRow, ServerSnapshot, SessionTask,
    WebError, WebSuccess,
};
use dioxus::prelude::*;
use schronu_shared::rho::RhoHistory;

#[cfg(feature = "server")]
use crate::WebWorkerHandle;
#[cfg(feature = "server")]
use dioxus::fullstack::axum::Extension;

pub type WebOperationResult<T> = Result<T, WebError>;

#[server(endpoint = "web_prepare_offline")]
pub async fn prepare_offline(
    active_task_ids: Option<Vec<String>>,
) -> Result<WebOperationResult<OfflineBundle>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(extract_worker()
            .await?
            .prepare_offline(active_task_ids.unwrap_or_default())
            .await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_sync_offline_operation")]
pub async fn sync_offline_operation(
    request: OfflineOperation,
) -> Result<WebOperationResult<()>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(extract_worker()
            .await?
            .sync_offline_operation(request)
            .await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_create_task")]
pub async fn create_task(
    request: CreateTaskRequest,
) -> Result<WebOperationResult<WebSuccess<CreateTaskResult>>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(extract_worker().await?.create_task(request).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_bootstrap")]
pub async fn bootstrap() -> Result<WebOperationResult<ServerSnapshot>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(dispatch_bootstrap(extract_worker().await?).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_resolve_obsidian_search_uri")]
pub async fn resolve_obsidian_search_uri(
    task_id: String,
) -> Result<WebOperationResult<String>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(extract_worker()
            .await?
            .resolve_obsidian_search_uri(task_id)
            .await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_resolve_task_link")]
pub async fn resolve_task_link(
    task_id: String,
) -> Result<WebOperationResult<Option<String>>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(extract_worker().await?.resolve_task_link(task_id).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_list_tasks")]
pub async fn list_tasks(
    request: ListTasksRequest,
) -> Result<WebOperationResult<WebSuccess<Vec<ScheduledTaskRow>>>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(dispatch_list_tasks(extract_worker().await?, request).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_list_completed_tasks")]
pub async fn list_completed_tasks(
    request: ListCompletedTasksRequest,
) -> Result<WebOperationResult<WebSuccess<CompletedTaskReport>>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(dispatch_list_completed_tasks(extract_worker().await?, request).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_rho_history")]
pub async fn rho_history(
    request: ListCompletedTasksRequest,
) -> Result<WebOperationResult<RhoHistory>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(extract_worker().await?.rho_history(request).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_list_all_tasks")]
pub async fn list_all_tasks(
    request: ListAllTasksRequest,
) -> Result<WebOperationResult<WebSuccess<AllTaskPage>>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(dispatch_list_all_tasks(extract_worker().await?, request).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_load_band")]
pub async fn load_band() -> Result<WebOperationResult<WebSuccess<LoadData>>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(dispatch_load_band(extract_worker().await?).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_auto_session")]
pub async fn auto_session(
    max_minutes: Option<i64>,
) -> Result<WebOperationResult<WebSuccess<Option<SessionTask>>>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(dispatch_auto_session(extract_worker().await?, max_minutes).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_set_repetition_skip")]
pub async fn set_repetition_skip(
    request: crate::RepetitionSkipRequest,
) -> Result<WebOperationResult<ServerSnapshot>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(extract_worker().await?.set_repetition_skip(request).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_defer_task")]
pub async fn defer_task(
    request: DeferTaskRequest,
) -> Result<WebOperationResult<ServerSnapshot>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(dispatch_defer_task(extract_worker().await?, request).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_record_session")]
pub async fn record_session(
    request: RecordSessionRequest,
) -> Result<WebOperationResult<WebSuccess<RecordSessionResult>>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(dispatch_record_session(extract_worker().await?, request).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_complete_work_slice")]
pub async fn complete_work_slice(
    request: RecordSessionRequest,
) -> Result<WebOperationResult<WebSuccess<RecordSessionResult>>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(extract_worker().await?.complete_work_slice(request).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[server(endpoint = "web_complete_session")]
pub async fn complete_session(
    request: CompleteSessionRequest,
) -> Result<WebOperationResult<CompleteSessionResponse>, ServerFnError> {
    #[cfg(feature = "server")]
    {
        Ok(dispatch_complete_session(extract_worker().await?, request).await)
    }
    #[cfg(not(feature = "server"))]
    unreachable!("server function body only runs on the server")
}

#[cfg(feature = "server")]
async fn extract_worker() -> Result<WebWorkerHandle, ServerFnError> {
    let Extension(worker) =
        dioxus::fullstack::FullstackContext::extract::<Extension<WebWorkerHandle>, _>()
            .await
            .map_err(|error| ServerFnError::new(error.to_string()))?;
    Ok(worker)
}

#[cfg(feature = "server")]
async fn dispatch_bootstrap(worker: WebWorkerHandle) -> WebOperationResult<ServerSnapshot> {
    worker.bootstrap().await
}

#[cfg(feature = "server")]
async fn dispatch_list_tasks(
    worker: WebWorkerHandle,
    request: ListTasksRequest,
) -> WebOperationResult<WebSuccess<Vec<ScheduledTaskRow>>> {
    worker.list_tasks(request).await
}

#[cfg(feature = "server")]
async fn dispatch_list_completed_tasks(
    worker: WebWorkerHandle,
    request: ListCompletedTasksRequest,
) -> WebOperationResult<WebSuccess<CompletedTaskReport>> {
    worker.list_completed_tasks(request).await
}

#[cfg(feature = "server")]
async fn dispatch_list_all_tasks(
    worker: WebWorkerHandle,
    request: ListAllTasksRequest,
) -> WebOperationResult<WebSuccess<AllTaskPage>> {
    worker.list_all_tasks(request).await
}

#[cfg(feature = "server")]
async fn dispatch_load_band(worker: WebWorkerHandle) -> WebOperationResult<WebSuccess<LoadData>> {
    worker.load_band().await
}

#[cfg(feature = "server")]
async fn dispatch_auto_session(
    worker: WebWorkerHandle,
    max_minutes: Option<i64>,
) -> WebOperationResult<WebSuccess<Option<SessionTask>>> {
    worker.auto_session(max_minutes).await
}

#[cfg(feature = "server")]
async fn dispatch_defer_task(
    worker: WebWorkerHandle,
    request: DeferTaskRequest,
) -> WebOperationResult<ServerSnapshot> {
    worker.defer_task(request).await
}

#[cfg(feature = "server")]
async fn dispatch_record_session(
    worker: WebWorkerHandle,
    request: RecordSessionRequest,
) -> WebOperationResult<WebSuccess<RecordSessionResult>> {
    worker.record_session(request).await
}

#[cfg(feature = "server")]
async fn dispatch_complete_session(
    worker: WebWorkerHandle,
    request: CompleteSessionRequest,
) -> WebOperationResult<CompleteSessionResponse> {
    worker.complete_session(request).await
}

#[cfg(all(test, feature = "server"))]
mod tests {
    use super::{
        dispatch_auto_session, dispatch_bootstrap, dispatch_complete_session, dispatch_defer_task,
        dispatch_list_all_tasks, dispatch_list_completed_tasks, dispatch_list_tasks,
        dispatch_load_band, dispatch_record_session, WebOperationResult,
    };
    use crate::{
        AllTaskPage, CompleteSessionRequest, CompleteSessionResponse, CompletedTaskReport,
        DeferTaskRequest, ListAllTasksRequest, ListCompletedTasksRequest, ListTasksRequest,
        LoadData, RecordSessionRequest, RecordSessionResult, RetryAdvice, RoutineLoadReport,
        ScheduledTaskRow, ServerSnapshot, SessionTask, WebError, WebOperations, WebSuccess,
        WebWorkerHandle,
    };
    use dioxus::fullstack::axum::http::Request;
    use dioxus::fullstack::FullstackContext;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    #[test]
    fn resolve_task_link_endpointはworkerからurl有無を返す() {
        let calls = Arc::new(AtomicUsize::new(0));
        let worker_calls = Arc::clone(&calls);
        let worker = WebWorkerHandle::spawn(move || CountingOperations {
            calls: worker_calls,
            bootstrap_error: None,
            all_task_cursors: Arc::new(Mutex::new(Vec::new())),
        });
        let mut request = Request::builder().body(()).unwrap();
        request.extensions_mut().insert(worker);
        let context = FullstackContext::new(request.into_parts().0);
        let found = futures::executor::block_on(
            context.scope(super::resolve_task_link("task-link".to_owned())),
        );
        assert_eq!(
            found.unwrap(),
            Ok(Some("https://example.com/link".to_owned()))
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn obsidian_endpointはworkerへ対象を1回送りuriとerrorを保つ() {
        let calls = Arc::new(AtomicUsize::new(0));
        let worker_calls = Arc::clone(&calls);
        let worker = WebWorkerHandle::spawn(move || CountingOperations {
            calls: worker_calls,
            bootstrap_error: None,
            all_task_cursors: Arc::new(Mutex::new(Vec::new())),
        });
        let mut request = Request::builder().body(()).unwrap();
        request.extensions_mut().insert(worker);
        let context = FullstackContext::new(request.into_parts().0);
        assert_eq!(
            futures::executor::block_on(
                context
                    .clone()
                    .scope(super::resolve_obsidian_search_uri("obsidian-task".into()))
            )
            .unwrap(),
            Ok("obsidian://search?vault=Work&query=root".into())
        );
        assert_eq!(
            futures::executor::block_on(
                context
                    .clone()
                    .scope(super::resolve_obsidian_search_uri("missing".into()))
            )
            .unwrap(),
            Err(operation_error())
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn 九endpoint境界はworkerへ各1回dispatchしてoperation_errorを内側に保つ() {
        let calls = Arc::new(AtomicUsize::new(0));
        let worker_calls = Arc::clone(&calls);
        let all_task_cursors = Arc::new(Mutex::new(Vec::new()));
        let worker_cursors = Arc::clone(&all_task_cursors);
        let worker = WebWorkerHandle::spawn(move || CountingOperations {
            calls: worker_calls,
            bootstrap_error: None,
            all_task_cursors: worker_cursors,
        });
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

        futures::executor::block_on(async {
            let _: WebOperationResult<ServerSnapshot> = dispatch_bootstrap(worker.clone()).await;
            let _: WebOperationResult<WebSuccess<Vec<ScheduledTaskRow>>> = dispatch_list_tasks(
                worker.clone(),
                ListTasksRequest {
                    logical_date: "2026-09-05".to_owned(),
                },
            )
            .await;
            let _: WebOperationResult<WebSuccess<CompletedTaskReport>> =
                dispatch_list_completed_tasks(
                    worker.clone(),
                    ListCompletedTasksRequest {
                        logical_date: "2026-09-04".to_owned(),
                    },
                )
                .await;
            let _: WebOperationResult<WebSuccess<AllTaskPage>> = dispatch_list_all_tasks(
                worker.clone(),
                ListAllTasksRequest {
                    cursor: Some("opaque-cursor".to_owned()),
                },
            )
            .await;
            let _: WebOperationResult<WebSuccess<LoadData>> =
                dispatch_load_band(worker.clone()).await;
            let _: WebOperationResult<WebSuccess<Option<SessionTask>>> =
                dispatch_auto_session(worker.clone(), None).await;
            let _: WebOperationResult<ServerSnapshot> = dispatch_defer_task(
                worker.clone(),
                DeferTaskRequest {
                    task_id: "task".to_owned(),
                    selected_logical_date: "2026-09-05".to_owned(),
                    expected_plan: crate::DeferPlan {
                        mode: crate::DeferMode::Normal,
                        requested_pending_until_epoch_ms: 1_000,
                        effective_pending_until_epoch_ms: None,
                        repetition_interval_days: None,
                    },
                },
            )
            .await;
            let _: WebOperationResult<WebSuccess<RecordSessionResult>> =
                dispatch_record_session(worker.clone(), request.clone()).await;
            let completed: WebOperationResult<CompleteSessionResponse> =
                dispatch_complete_session(worker, complete_request).await;
            assert_eq!(
                completed,
                Ok(WebSuccess {
                    snapshot: snapshot(),
                    data: None
                })
            );
        });

        assert_eq!(calls.load(Ordering::SeqCst), 9);
        assert_eq!(
            *all_task_cursors.lock().unwrap(),
            [Some("opaque-cursor".to_owned())]
        );
    }

    #[test]
    fn 公開endpointはextensionからworkerを抽出しoperation_errorを内側に保持する() {
        let calls = Arc::new(AtomicUsize::new(0));
        let worker_calls = Arc::clone(&calls);
        let sentinel = WebError {
            code: "sentinel_operation_error".to_owned(),
            message: "sentinel".to_owned(),
            retry_advice: RetryAdvice::ManualCheck,
            current_actual_work_seconds: None,
        };
        let worker_error = sentinel.clone();
        let worker = WebWorkerHandle::spawn(move || CountingOperations {
            calls: worker_calls,
            bootstrap_error: Some(worker_error),
            all_task_cursors: Arc::new(Mutex::new(Vec::new())),
        });
        let mut request = Request::builder().body(()).unwrap();
        request.extensions_mut().insert(worker);
        let context = FullstackContext::new(request.into_parts().0);

        let outer = futures::executor::block_on(context.scope(super::bootstrap()));
        let inner = outer.expect("Extension extraction is a transport success");

        assert_eq!(inner, Err(sentinel));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    fn operation_error() -> WebError {
        WebError {
            code: "task_not_found".into(),
            message: "検索対象が存在しません。".into(),
            retry_advice: RetryAdvice::Retry,
            current_actual_work_seconds: None,
        }
    }

    struct CountingOperations {
        calls: Arc<AtomicUsize>,
        bootstrap_error: Option<WebError>,
        all_task_cursors: Arc<Mutex<Vec<Option<String>>>>,
    }

    impl CountingOperations {
        fn count(&self) {
            self.calls.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl WebOperations for CountingOperations {
        fn resolve_obsidian_search_uri(&mut self, task_id: String) -> Result<String, WebError> {
            self.count();
            if task_id == "obsidian-task" {
                Ok("obsidian://search?vault=Work&query=root".into())
            } else {
                Err(operation_error())
            }
        }

        fn resolve_task_link(&mut self, task_id: String) -> Result<Option<String>, WebError> {
            self.count();
            Ok((task_id == "task-link").then(|| "https://example.com/link".to_owned()))
        }

        fn bootstrap(&mut self) -> Result<ServerSnapshot, WebError> {
            self.count();
            match self.bootstrap_error.take() {
                Some(error) => Err(error),
                None => Ok(snapshot()),
            }
        }

        fn list_tasks(
            &mut self,
            _request: ListTasksRequest,
        ) -> Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError> {
            self.count();
            Ok(WebSuccess {
                snapshot: snapshot(),
                data: Vec::new(),
            })
        }

        fn list_completed_tasks(
            &mut self,
            _request: ListCompletedTasksRequest,
        ) -> Result<WebSuccess<CompletedTaskReport>, WebError> {
            self.count();
            Ok(WebSuccess {
                snapshot: snapshot(),
                data: CompletedTaskReport {
                    rows: Vec::new(),
                    in_progress_actual_work_seconds: None,
                    total_actual_work_seconds: 0,
                    available_seconds: 0,
                    recorded_percentage: None,
                },
            })
        }

        fn list_all_tasks(
            &mut self,
            request: ListAllTasksRequest,
        ) -> Result<WebSuccess<AllTaskPage>, WebError> {
            self.count();
            self.all_task_cursors.lock().unwrap().push(request.cursor);
            Ok(WebSuccess {
                snapshot: snapshot(),
                data: AllTaskPage {
                    rows: Vec::new(),
                    next_cursor: None,
                },
            })
        }

        fn load_band(&mut self) -> Result<WebSuccess<LoadData>, WebError> {
            self.count();
            Ok(WebSuccess {
                snapshot: snapshot(),
                data: LoadData {
                    repetition_skip_sources: Vec::new(),
                    band_days: Vec::new(),
                    routine_load: RoutineLoadReport {
                        start_date: "2026-09-05".to_owned(),
                        end_date: "2026-10-02".to_owned(),
                        horizon_day_count: 28,
                        forecast_by_date: Default::default(),
                        full_day_available_seconds_by_date: Default::default(),
                        rows: Vec::new(),
                    },
                },
            })
        }

        fn auto_session(
            &mut self,
            _max_minutes: Option<i64>,
        ) -> Result<WebSuccess<Option<SessionTask>>, WebError> {
            self.count();
            Ok(WebSuccess {
                snapshot: snapshot(),
                data: None,
            })
        }

        fn defer_task(&mut self, _request: DeferTaskRequest) -> Result<ServerSnapshot, WebError> {
            self.count();
            Ok(snapshot())
        }

        fn record_session(
            &mut self,
            _request: RecordSessionRequest,
        ) -> Result<WebSuccess<RecordSessionResult>, WebError> {
            self.count();
            Ok(WebSuccess {
                snapshot: snapshot(),
                data: RecordSessionResult {
                    actual_work_seconds: 2,
                },
            })
        }

        fn complete_session(
            &mut self,
            _request: CompleteSessionRequest,
        ) -> Result<CompleteSessionResponse, WebError> {
            self.count();
            Ok(crate::WebSuccess {
                snapshot: snapshot(),
                data: None,
            })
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
}
