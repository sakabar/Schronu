use schronu_web::{
    web_error_codes, AllTaskPage, CompleteSessionRequest, CompleteSessionResponse,
    CompletedTaskReport, CreateTaskRequest, CreateTaskResult, DeferTaskRequest,
    ListAllTasksRequest, ListCompletedTasksRequest, ListTasksRequest, LoadData,
    RecordSessionRequest, RecordSessionResult, RetryAdvice, RoutineLoadReport, ScheduledTaskRow,
    ServerSnapshot, SessionTask, TaskCreationDay, WebError, WebOperations, WebSuccess,
    WebWorkerHandle,
};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

const STACK_WORKLOAD_CHILD: &str = "SCHRONU_WEB_STACK_WORKLOAD_CHILD";
const STACK_FRAME_BYTES: usize = 4 * 1024;
const STACK_DEPTH: usize = 3 * 1024;

#[test]
fn workerは10操作を送信順に専用threadで実行してpayloadを保持する() {
    let caller_thread = thread::current().id();
    let events = Arc::new(Mutex::new(Vec::new()));
    let factory_events = Arc::clone(&events);
    let worker = WebWorkerHandle::spawn(move || {
        factory_events
            .lock()
            .expect("event log must be writable")
            .push(Event::Factory(thread::current().id()));
        RecordingOperations {
            events: factory_events,
        }
    });
    let request = RecordSessionRequest {
        task_id: "task-1".to_owned(),
        started_at_epoch_ms: 123,
        ended_at_epoch_ms: None,
        expected_actual_work_seconds: 456,
    };
    let complete_request = CompleteSessionRequest {
        task_id: request.task_id.clone(),
        started_at_epoch_ms: request.started_at_epoch_ms,
        ended_at_epoch_ms: request.ended_at_epoch_ms,
        expected_actual_work_seconds: request.expected_actual_work_seconds,
        record_elapsed_seconds: false,
    };

    futures::executor::block_on(async {
        assert_eq!(worker.bootstrap().await, Ok(snapshot(1)));
        assert_eq!(
            worker
                .create_task(CreateTaskRequest {
                    name: "contract task".to_owned(),
                    estimated_work_minutes: Some(25),
                    creation_day: TaskCreationDay::Today,
                })
                .await,
            Ok(WebSuccess {
                snapshot: snapshot(10),
                data: CreateTaskResult {
                    task_id: "created-task".to_owned(),
                    pending_until_epoch_ms: 600,
                },
            })
        );
        assert_eq!(
            worker
                .list_tasks(ListTasksRequest {
                    logical_date: "2026-09-05".to_owned(),
                })
                .await,
            Ok(WebSuccess {
                snapshot: snapshot(2),
                data: Vec::new(),
            })
        );
        assert_eq!(
            worker
                .list_completed_tasks(ListCompletedTasksRequest {
                    logical_date: "2026-09-04".to_owned(),
                })
                .await,
            Ok(WebSuccess {
                snapshot: snapshot(9),
                data: completed_report(),
            })
        );
        assert_eq!(
            worker.load_band().await,
            Ok(WebSuccess {
                snapshot: snapshot(8),
                data: load_data(),
            })
        );
        assert_eq!(
            worker
                .list_all_tasks(ListAllTasksRequest {
                    cursor: Some("cursor".to_owned()),
                })
                .await,
            Ok(WebSuccess {
                snapshot: snapshot(7),
                data: AllTaskPage {
                    rows: Vec::new(),
                    next_cursor: None,
                },
            })
        );
        assert_eq!(
            worker.auto_session(None).await,
            Ok(WebSuccess {
                snapshot: snapshot(3),
                data: Some(task()),
            })
        );
        assert_eq!(
            worker.record_session(request.clone()).await,
            Ok(WebSuccess {
                snapshot: snapshot(4),
                data: RecordSessionResult {
                    actual_work_seconds: 456,
                },
            })
        );
        assert_eq!(
            worker.complete_session(complete_request).await,
            Ok(WebSuccess {
                snapshot: snapshot(5),
                data: None
            })
        );
        assert_eq!(
            worker
                .defer_task(DeferTaskRequest {
                    task_id: "task-1".to_owned(),
                    selected_logical_date: "2026-09-05".to_owned(),
                    expected_plan: schronu_web::DeferPlan {
                        mode: schronu_web::DeferMode::Normal,
                        requested_pending_until_epoch_ms: 1_000,
                        effective_pending_until_epoch_ms: None,
                        repetition_interval_days: None,
                    },
                })
                .await,
            Ok(snapshot(6))
        );
    });

    let events = events.lock().expect("event log must be readable");
    assert!(matches!(events[0], Event::Factory(id) if id != caller_thread));
    assert_eq!(
        &events[1..],
        &[
            Event::Bootstrap,
            Event::Create("contract task".to_owned(), Some(25), TaskCreationDay::Today),
            Event::List("2026-09-05".to_owned()),
            Event::ListCompleted("2026-09-04".to_owned()),
            Event::LoadBand,
            Event::ListAll(Some("cursor".to_owned())),
            Event::Auto(None),
            Event::Record(123, 456),
            Event::Complete(123, 456, false),
            Event::Defer("task-1".to_owned()),
        ]
    );
}

#[test]
fn worker停止時だけworker_unavailableをretry可能として返す() {
    let worker = WebWorkerHandle::spawn(|| PanickingOperations);

    let error = futures::executor::block_on(worker.bootstrap())
        .expect_err("stopped worker must return an error");

    assert_eq!(error.code, web_error_codes::WORKER_UNAVAILABLE);
    assert_eq!(error.retry_advice, RetryAdvice::Retry);
}

#[test]
fn workerは自動セッションの分数をoperationへ渡す() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&events);
    let worker = WebWorkerHandle::spawn(move || RecordingOperations { events: recorded });
    futures::executor::block_on(worker.auto_session(Some(30))).unwrap();
    assert_eq!(*events.lock().unwrap(), vec![Event::Auto(Some(30))]);
}

#[test]
fn workerは32mib_stackを要する操作を完了する() {
    if std::env::var_os(STACK_WORKLOAD_CHILD).is_some() {
        assert!(std::env::var_os("RUST_MIN_STACK").is_none());
        let worker = WebWorkerHandle::spawn(|| StackWorkloadOperations);

        assert_eq!(
            futures::executor::block_on(worker.bootstrap()),
            Ok(snapshot(1))
        );
        return;
    }

    let output = Command::new(std::env::current_exe().expect("test executable must be available"))
        .arg("--exact")
        .arg("workerは32mib_stackを要する操作を完了する")
        .arg("--nocapture")
        .env(STACK_WORKLOAD_CHILD, "1")
        .env_remove("RUST_MIN_STACK")
        .output()
        .expect("stack workload child process must start");

    assert!(
        output.status.success(),
        "stack workload child failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[derive(Debug, PartialEq)]
enum Event {
    Factory(thread::ThreadId),
    Bootstrap,
    Create(String, Option<i64>, TaskCreationDay),
    List(String),
    ListCompleted(String),
    ListAll(Option<String>),
    LoadBand,
    Auto(Option<i64>),
    Defer(String),
    Record(i64, i64),
    Complete(i64, i64, bool),
}

struct RecordingOperations {
    events: Arc<Mutex<Vec<Event>>>,
}

struct PanickingOperations;

struct StackWorkloadOperations;

impl WebOperations for StackWorkloadOperations {
    fn bootstrap(&mut self) -> Result<ServerSnapshot, WebError> {
        let checksum = consume_stack(STACK_DEPTH);
        std::hint::black_box(checksum);
        Ok(snapshot(1))
    }

    fn list_tasks(
        &mut self,
        _request: ListTasksRequest,
    ) -> Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError> {
        unreachable!()
    }

    fn list_completed_tasks(
        &mut self,
        _request: ListCompletedTasksRequest,
    ) -> Result<WebSuccess<CompletedTaskReport>, WebError> {
        unreachable!()
    }

    fn auto_session(
        &mut self,
        _max_minutes: Option<i64>,
    ) -> Result<WebSuccess<Option<SessionTask>>, WebError> {
        unreachable!()
    }

    fn list_all_tasks(
        &mut self,
        _request: ListAllTasksRequest,
    ) -> Result<WebSuccess<AllTaskPage>, WebError> {
        unreachable!()
    }

    fn defer_task(
        &mut self,
        _request: schronu_web::DeferTaskRequest,
    ) -> Result<ServerSnapshot, WebError> {
        unreachable!()
    }

    fn record_session(
        &mut self,
        _request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebError> {
        unreachable!()
    }

    fn complete_session(
        &mut self,
        _request: CompleteSessionRequest,
    ) -> Result<CompleteSessionResponse, WebError> {
        unreachable!()
    }
}

impl WebOperations for PanickingOperations {
    fn bootstrap(&mut self) -> Result<ServerSnapshot, WebError> {
        panic!("injected worker stop")
    }

    fn list_tasks(
        &mut self,
        _request: ListTasksRequest,
    ) -> Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError> {
        unreachable!()
    }

    fn list_completed_tasks(
        &mut self,
        _request: ListCompletedTasksRequest,
    ) -> Result<WebSuccess<CompletedTaskReport>, WebError> {
        unreachable!()
    }

    fn auto_session(
        &mut self,
        _max_minutes: Option<i64>,
    ) -> Result<WebSuccess<Option<SessionTask>>, WebError> {
        unreachable!()
    }

    fn list_all_tasks(
        &mut self,
        _request: ListAllTasksRequest,
    ) -> Result<WebSuccess<AllTaskPage>, WebError> {
        unreachable!()
    }

    fn defer_task(
        &mut self,
        _request: schronu_web::DeferTaskRequest,
    ) -> Result<ServerSnapshot, WebError> {
        unreachable!()
    }

    fn record_session(
        &mut self,
        _request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebError> {
        unreachable!()
    }

    fn complete_session(
        &mut self,
        _request: CompleteSessionRequest,
    ) -> Result<CompleteSessionResponse, WebError> {
        unreachable!()
    }
}

impl WebOperations for RecordingOperations {
    fn create_task(
        &mut self,
        request: CreateTaskRequest,
    ) -> Result<WebSuccess<CreateTaskResult>, WebError> {
        self.events.lock().unwrap().push(Event::Create(
            request.name,
            request.estimated_work_minutes,
            request.creation_day,
        ));
        Ok(WebSuccess {
            snapshot: snapshot(10),
            data: CreateTaskResult {
                task_id: "created-task".to_owned(),
                pending_until_epoch_ms: 600,
            },
        })
    }

    fn bootstrap(&mut self) -> Result<ServerSnapshot, WebError> {
        self.events.lock().unwrap().push(Event::Bootstrap);
        Ok(snapshot(1))
    }

    fn list_tasks(
        &mut self,
        request: ListTasksRequest,
    ) -> Result<WebSuccess<Vec<ScheduledTaskRow>>, WebError> {
        self.events
            .lock()
            .unwrap()
            .push(Event::List(request.logical_date));
        Ok(WebSuccess {
            snapshot: snapshot(2),
            data: Vec::new(),
        })
    }

    fn list_completed_tasks(
        &mut self,
        request: ListCompletedTasksRequest,
    ) -> Result<WebSuccess<CompletedTaskReport>, WebError> {
        self.events
            .lock()
            .unwrap()
            .push(Event::ListCompleted(request.logical_date));
        Ok(WebSuccess {
            snapshot: snapshot(9),
            data: completed_report(),
        })
    }

    fn auto_session(
        &mut self,
        max_minutes: Option<i64>,
    ) -> Result<WebSuccess<Option<SessionTask>>, WebError> {
        self.events.lock().unwrap().push(Event::Auto(max_minutes));
        Ok(WebSuccess {
            snapshot: snapshot(3),
            data: Some(task()),
        })
    }

    fn list_all_tasks(
        &mut self,
        request: ListAllTasksRequest,
    ) -> Result<WebSuccess<AllTaskPage>, WebError> {
        self.events
            .lock()
            .unwrap()
            .push(Event::ListAll(request.cursor));
        Ok(WebSuccess {
            snapshot: snapshot(7),
            data: AllTaskPage {
                rows: Vec::new(),
                next_cursor: None,
            },
        })
    }

    fn load_band(&mut self) -> Result<WebSuccess<LoadData>, WebError> {
        self.events.lock().unwrap().push(Event::LoadBand);
        Ok(WebSuccess {
            snapshot: snapshot(8),
            data: load_data(),
        })
    }

    fn defer_task(
        &mut self,
        request: schronu_web::DeferTaskRequest,
    ) -> Result<ServerSnapshot, WebError> {
        self.events
            .lock()
            .unwrap()
            .push(Event::Defer(request.task_id));
        Ok(snapshot(6))
    }

    fn record_session(
        &mut self,
        request: RecordSessionRequest,
    ) -> Result<WebSuccess<RecordSessionResult>, WebError> {
        self.events.lock().unwrap().push(Event::Record(
            request.started_at_epoch_ms,
            request.expected_actual_work_seconds,
        ));
        Ok(WebSuccess {
            snapshot: snapshot(4),
            data: RecordSessionResult {
                actual_work_seconds: 456,
            },
        })
    }

    fn complete_session(
        &mut self,
        request: CompleteSessionRequest,
    ) -> Result<CompleteSessionResponse, WebError> {
        self.events.lock().unwrap().push(Event::Complete(
            request.started_at_epoch_ms,
            request.expected_actual_work_seconds,
            request.record_elapsed_seconds,
        ));
        Ok(schronu_web::WebSuccess {
            snapshot: snapshot(5),
            data: None,
        })
    }
}

fn snapshot(observed_at_epoch_ms: i64) -> ServerSnapshot {
    ServerSnapshot {
        start_of_day_minutes: 360,
        observed_at_epoch_ms,
        logical_date: "2026-09-05".to_owned(),
        buffer_seconds: 60,
    }
}

fn load_data() -> LoadData {
    LoadData {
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
    }
}

fn task() -> SessionTask {
    SessionTask {
        estimate_success_percentage: None,
        start_time_epoch_ms: None,
        pending_until_epoch_ms: None,
        task_id: "task-1".to_owned(),
        task_name: "task".to_owned(),
        estimated_work_seconds: 900,
        actual_work_seconds: 456,
    }
}

fn completed_report() -> CompletedTaskReport {
    CompletedTaskReport {
        rows: Vec::new(),
        in_progress_actual_work_seconds: None,
        total_actual_work_seconds: 3_600,
        available_seconds: 28_800,
        recorded_percentage: Some(13),
    }
}

#[inline(never)]
fn consume_stack(depth: usize) -> usize {
    let frame = [depth as u8; STACK_FRAME_BYTES];
    std::hint::black_box(&frame);
    let nested = if depth == 0 {
        0
    } else {
        consume_stack(depth - 1)
    };
    std::hint::black_box(&frame);
    nested.wrapping_add(frame[depth % STACK_FRAME_BYTES] as usize)
}
