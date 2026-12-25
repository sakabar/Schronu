use super::diagnostics::READ_TRANSPORT_ERROR_MESSAGE;
use super::*;
use crate::{AllTaskPage, AllTaskRow, ListAllTasksRequest, WebSuccess};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ListSelection {
    Date,
    All,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AllTasksStatus {
    NotLoaded,
    Loading,
    Loaded,
    Failed,
    Invalidated,
}

struct LoadingAllTasks {
    rows: Vec<AllTaskRow>,
    expected_request_id: u64,
    expected_cursor: Option<String>,
}

enum AllTasksLoadState {
    NotLoaded,
    Loading(LoadingAllTasks),
    Loaded,
    Failed(ServerFailure),
    Invalidated,
}

pub(super) struct AllTasksState {
    pub(super) selection: ListSelection,
    load: AllTasksLoadState,
    rows: Option<Vec<AllTaskRow>>,
}

impl AllTasksState {
    pub(super) fn new() -> Self {
        Self {
            selection: ListSelection::Date,
            load: AllTasksLoadState::NotLoaded,
            rows: None,
        }
    }
}

impl ClientState {
    pub fn list_selection(&self) -> ListSelection {
        self.all_tasks.selection
    }

    pub fn all_tasks_status(&self) -> AllTasksStatus {
        match self.all_tasks.load {
            AllTasksLoadState::NotLoaded => AllTasksStatus::NotLoaded,
            AllTasksLoadState::Loading(_) => AllTasksStatus::Loading,
            AllTasksLoadState::Loaded => AllTasksStatus::Loaded,
            AllTasksLoadState::Failed(_) => AllTasksStatus::Failed,
            AllTasksLoadState::Invalidated => AllTasksStatus::Invalidated,
        }
    }

    pub fn all_task_rows(&self) -> Option<&[AllTaskRow]> {
        self.all_tasks.rows.as_deref()
    }

    pub fn all_tasks_failure(&self) -> Option<&ServerFailure> {
        match &self.all_tasks.load {
            AllTasksLoadState::Failed(error) => Some(error),
            _ => None,
        }
    }

    pub fn all_tasks_failure_message(&self) -> Option<&str> {
        match &self.all_tasks.load {
            AllTasksLoadState::Failed(ServerFailure::Operation(error)) => Some(&error.message),
            AllTasksLoadState::Failed(ServerFailure::Transport(_)) => {
                Some(READ_TRANSPORT_ERROR_MESSAGE)
            }
            _ => None,
        }
    }

    pub fn select_logical_date(&mut self, logical_date: &str) -> ClientEffect {
        self.all_tasks.selection = ListSelection::Date;
        self.request_active_list(logical_date)
    }

    pub fn select_all_tasks(&mut self) -> ClientEffect {
        self.all_tasks.selection = ListSelection::All;
        if matches!(
            self.all_tasks.load,
            AllTasksLoadState::NotLoaded | AllTasksLoadState::Invalidated
        ) {
            self.start_all_tasks_request()
        } else {
            ClientEffect::None
        }
    }

    pub fn retry_all_tasks(&mut self) -> ClientEffect {
        if matches!(self.all_tasks.load, AllTasksLoadState::Failed(_)) {
            self.all_tasks.selection = ListSelection::All;
            self.start_all_tasks_request()
        } else {
            ClientEffect::None
        }
    }

    #[cfg(any(
        all(test, any(feature = "web", feature = "server")),
        all(feature = "web", target_arch = "wasm32")
    ))]
    pub(crate) fn refresh_list_and_load(&mut self) -> ClientEffect {
        if self.all_tasks.selection == ListSelection::All {
            self.start_all_tasks_request()
        } else {
            let effect = self.request_selected_or_current_list();
            if effect == ClientEffect::None {
                self.require_list_after_bootstrap();
                self.request_bootstrap()
            } else {
                effect
            }
        }
    }

    pub(super) fn cancel_all_tasks_request(&mut self) {
        if matches!(self.all_tasks.load, AllTasksLoadState::Loading(_)) {
            self.all_tasks.load = if self.all_tasks.rows.is_some() {
                AllTasksLoadState::Loaded
            } else {
                AllTasksLoadState::NotLoaded
            };
        }
    }

    fn start_all_tasks_request(&mut self) -> ClientEffect {
        let Some(request_id) = self.allocate_read_request_id() else {
            return ClientEffect::None;
        };
        self.supersede_list_refresh();
        self.all_tasks.load = AllTasksLoadState::Loading(LoadingAllTasks {
            rows: Vec::new(),
            expected_request_id: request_id,
            expected_cursor: None,
        });
        ClientEffect::ListAllTasks {
            request_id,
            request: ListAllTasksRequest { cursor: None },
        }
    }

    pub(super) fn request_invalidated_all_tasks_or_load_band(&mut self) -> ClientEffect {
        if self.all_tasks.selection == ListSelection::All
            && matches!(self.all_tasks.load, AllTasksLoadState::Invalidated)
        {
            self.start_all_tasks_request()
        } else {
            self.request_load_band()
        }
    }

    pub fn apply_all_tasks_result(
        &mut self,
        request_id: u64,
        request: ListAllTasksRequest,
        result: Result<WebSuccess<AllTaskPage>, ServerFailure>,
    ) -> ClientEffect {
        let invocation = ServerActionInvocation::ListAllTasks(request.clone());
        let current = std::mem::replace(&mut self.all_tasks.load, AllTasksLoadState::NotLoaded);
        let AllTasksLoadState::Loading(mut loading) = current else {
            self.all_tasks.load = current;
            return ClientEffect::None;
        };
        if loading.expected_request_id != request_id || loading.expected_cursor != request.cursor {
            self.all_tasks.load = AllTasksLoadState::Loading(loading);
            return ClientEffect::None;
        }

        match result {
            Ok(success) => {
                let boundary_changed = self.snapshot().is_some_and(|current| {
                    current.start_of_day_minutes != success.snapshot.start_of_day_minutes
                });
                let invalid_boundary = success.snapshot.start_of_day_minutes >= 1440;
                let applied = self.apply_snapshot_metadata(success.snapshot);
                if invalid_boundary
                    || (boundary_changed && (applied.is_none() || request.cursor.is_some()))
                {
                    return self.start_all_tasks_request();
                }
                loading.rows.extend(success.data.rows);
                self.record_server_success(invocation);
                let Some(next_cursor) = success.data.next_cursor else {
                    self.all_tasks.rows = Some(loading.rows);
                    self.all_tasks.load = AllTasksLoadState::Loaded;
                    return self.request_load_band();
                };
                let Some(next_request_id) = self.allocate_read_request_id() else {
                    self.all_tasks.load = AllTasksLoadState::Failed(ServerFailure::Transport(
                        "request id exhausted".to_owned(),
                    ));
                    return ClientEffect::None;
                };
                let request = ListAllTasksRequest {
                    cursor: Some(next_cursor.clone()),
                };
                self.all_tasks.load = AllTasksLoadState::Loading(LoadingAllTasks {
                    rows: loading.rows,
                    expected_request_id: next_request_id,
                    expected_cursor: Some(next_cursor),
                });
                ClientEffect::ListAllTasks {
                    request_id: next_request_id,
                    request,
                }
            }
            Err(error) => {
                self.all_tasks.load = AllTasksLoadState::Failed(error);
                self.request_load_band()
            }
        }
    }

    pub(super) fn invalidate_all_tasks(&mut self) {
        self.all_tasks.rows = None;
        if matches!(
            self.all_tasks.load,
            AllTasksLoadState::Loading(_)
                | AllTasksLoadState::Loaded
                | AllTasksLoadState::Failed(_)
        ) {
            self.all_tasks.load = AllTasksLoadState::Invalidated;
        }
    }
}
