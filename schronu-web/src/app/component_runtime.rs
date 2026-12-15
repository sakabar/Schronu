use crate::client::date_input::DateInputState;
use crate::client::state::{
    load_client_state_for_ui, ActiveTab, ClientEffect, ClientState, ListMode, ListSelection,
};
use crate::client::view_state::{load_view_state, store_view_state, StoredActiveList, ViewState};
use crate::client::work_sessions::KeyValueStorage;
use crate::{CreateTaskRequest, DeferPlan, SessionTask, TaskCreationDay};

use super::date_navigation::{project_date_buttons, DateButtonViewModel};
use super::effect_dispatcher::{apply_response, ClientResponse};
use super::session_view::{SessionAction, SessionActionKind};

pub(crate) enum ComponentAction {
    RetryRefresh,
    SwitchTab(ActiveTab),
    Tick {
        wall_now_epoch_ms: i64,
    },
    SelectDate(String),
    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    SwitchListMode(ListMode),
    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    SelectLoadDate(String),
    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    SelectRhoDate(chrono::NaiveDate),
    RefreshLoad,
    #[allow(dead_code)]
    SelectAllTasks,
    #[allow(dead_code)]
    RetryAllTasks,
    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    CreateTask(CreateTaskRequest),
    AutoSession,
    TimedAutoSession(i64),
    AddSession {
        task: SessionTask,
        is_leaf: bool,
    },
    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    SetRepetitionSkip(crate::RepetitionSkipRequest),
    #[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
    DeferTask {
        task_id: String,
        expected_plan: DeferPlan,
    },
    RestartSessionWithoutRecording(String),
    DiscardSession(String),
    RecordSession(String),
    CompleteWorkSlice(String),
    CompleteSession(String),
    CompleteSessionWithoutRecording(String),
    ResumeCompletionConflict(String),
    ConfirmCompletionConflict(String),
    ConfirmRepositoryChecked,
    EnableCarryLock,
    ArmCarryLock,
    RelockCarryLock,
    DisableCarryLock,
}

pub(crate) fn component_action_from_date_input(
    date_input: &mut DateInputState,
    current_logical_date: &str,
    list_mode: ListMode,
) -> Option<ComponentAction> {
    date_input
        .submit_for_mode(current_logical_date, list_mode)
        .map(ComponentAction::SelectDate)
}

pub(super) fn load_date_input_text(logical_date: &str, has_date_button: bool) -> String {
    if has_date_button {
        return String::new();
    }
    logical_date
        .parse::<chrono::NaiveDate>()
        .map(|day| day.format("%Y/%-m/%-d").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) fn component_action_from_date_button(
    date_input: &mut DateInputState,
    logical_date: String,
) -> ComponentAction {
    date_input.clear();
    ComponentAction::SelectDate(logical_date)
}

pub(crate) fn reset_task_name_filter_after_session_add(
    task_name_filter: &mut String,
    previous_session_count: usize,
    current_session_count: usize,
) {
    if current_session_count > previous_session_count {
        task_name_filter.clear();
    }
}

pub(crate) fn component_action_from_session_action(action: SessionAction) -> ComponentAction {
    match action.kind {
        SessionActionKind::RestartWithoutRecording => {
            ComponentAction::RestartSessionWithoutRecording(action.task_id)
        }
        SessionActionKind::Discard => ComponentAction::DiscardSession(action.task_id),
        SessionActionKind::Record => ComponentAction::RecordSession(action.task_id),
        SessionActionKind::WorkSlice => ComponentAction::CompleteWorkSlice(action.task_id),
        SessionActionKind::Complete => ComponentAction::CompleteSession(action.task_id),
        SessionActionKind::CompleteWithoutRecording => {
            ComponentAction::CompleteSessionWithoutRecording(action.task_id)
        }
        SessionActionKind::ResumeCompletionConflict => {
            ComponentAction::ResumeCompletionConflict(action.task_id)
        }
        SessionActionKind::ConfirmCompletionConflict => {
            ComponentAction::ConfirmCompletionConflict(action.task_id)
        }
    }
}

pub(crate) fn component_actions_from_session_action(
    action: SessionAction,
    ended_at_epoch_ms: i64,
) -> Vec<ComponentAction> {
    let uses_click_time = matches!(
        action.kind,
        SessionActionKind::RestartWithoutRecording
            | SessionActionKind::Record
            | SessionActionKind::WorkSlice
            | SessionActionKind::Complete
            | SessionActionKind::CompleteWithoutRecording
            | SessionActionKind::ResumeCompletionConflict
    );
    let mutation = component_action_from_session_action(action);
    if uses_click_time {
        vec![
            ComponentAction::Tick {
                wall_now_epoch_ms: ended_at_epoch_ms,
            },
            mutation,
        ]
    } else {
        vec![mutation]
    }
}

pub(crate) fn initialize_client<S: KeyValueStorage>(
    storage: &S,
    wall_now_epoch_ms: i64,
) -> (ClientState, ClientEffect) {
    let mut state = load_client_state_for_ui(storage, wall_now_epoch_ms);
    let effect = state.request_bootstrap();
    (state, effect)
}

#[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
pub(crate) struct ComponentOrchestrator {
    state: Option<ClientState>,
    mounted: bool,
    pending_server_effects: usize,
    refresh_state: RefreshState,
    background_load_request_id: Option<u64>,
    date_input: DateInputState,
    task_name_filter: String,
    create_name: String,
    create_minutes: String,
    creation_day: TaskCreationDay,
    create_error: Option<String>,
    create_success: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RefreshState {
    Bootstrap(u64),
    List(u64),
    Failed,
    Fresh,
}

#[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
impl ComponentOrchestrator {
    pub fn new() -> Self {
        Self {
            state: None,
            mounted: false,
            pending_server_effects: 0,
            refresh_state: RefreshState::Bootstrap(0),
            background_load_request_id: None,
            date_input: DateInputState::default(),
            task_name_filter: String::new(),
            create_name: String::new(),
            create_minutes: String::new(),
            creation_day: TaskCreationDay::default(),
            create_error: None,
            create_success: None,
        }
    }

    pub fn state(&self) -> Option<&ClientState> {
        self.state.as_ref()
    }

    pub fn open_timer_shortcut(
        &mut self,
        task_id: &str,
        supported: bool,
        now_epoch_ms: i64,
        monotonic_now_ms: u64,
        open: impl FnOnce(&str) -> Result<(), String>,
    ) -> Option<Result<(), String>> {
        let busy = self.server_effect_in_flight();
        super::timer_shortcut::open_timer_shortcut(
            self.state.as_mut()?,
            supported,
            busy,
            task_id,
            now_epoch_ms,
            monotonic_now_ms,
            open,
        )
    }

    pub fn server_effect_in_flight(&self) -> bool {
        self.pending_server_effects > 0
    }

    pub fn background_refreshing(&self) -> bool {
        matches!(
            self.refresh_state,
            RefreshState::Bootstrap(_) | RefreshState::List(_)
        )
    }

    pub fn refresh_failed(&self) -> bool {
        self.refresh_state == RefreshState::Failed
    }

    pub fn server_actions_blocked(&self) -> bool {
        self.refresh_state != RefreshState::Fresh
    }

    pub fn date_input(&self) -> &DateInputState {
        &self.date_input
    }

    pub fn task_name_filter(&self) -> &str {
        &self.task_name_filter
    }

    pub fn create_name(&self) -> &str {
        &self.create_name
    }
    pub fn create_minutes(&self) -> &str {
        &self.create_minutes
    }
    pub fn creation_day(&self) -> TaskCreationDay {
        self.creation_day
    }

    pub fn create_error(&self) -> Option<&str> {
        self.create_error.as_deref()
    }
    pub fn create_success(&self) -> Option<&str> {
        self.create_success.as_deref()
    }

    pub fn edit_create_name(&mut self, value: String) {
        self.create_name = value;
        self.create_error = None;
        self.create_success = None;
    }

    pub fn edit_create_minutes(&mut self, value: String) {
        self.create_minutes = value;
        self.create_error = None;
        self.create_success = None;
    }

    pub fn edit_creation_day(&mut self, value: TaskCreationDay) {
        self.creation_day = value;
        self.create_error = None;
        self.create_success = None;
    }

    pub fn submit_create_task<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        monotonic_now_ms: u64,
    ) -> ClientEffect {
        let name = self.create_name.trim();
        if name.is_empty() || {
            let digits = name.strip_prefix(['+', '-']).unwrap_or(name);
            !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
        } {
            self.create_error = Some("タスク名を確認してください。".to_owned());
            return ClientEffect::None;
        }
        let estimated_work_minutes = if self.create_minutes.trim().is_empty() {
            None
        } else {
            match self.create_minutes.trim().parse::<i64>() {
                Ok(value) if value >= 0 => Some(value),
                _ => {
                    self.create_error =
                        Some("見積時間には0以上の整数を入力してください。".to_owned());
                    return ClientEffect::None;
                }
            }
        };
        self.create_error = None;
        self.create_success = None;
        self.action(
            storage,
            monotonic_now_ms,
            ComponentAction::CreateTask(CreateTaskRequest {
                name: self.create_name.clone(),
                estimated_work_minutes,
                creation_day: self.creation_day,
            }),
        )
    }

    #[cfg(test)]
    pub fn date_button_models(&self) -> Vec<DateButtonViewModel> {
        self.state()
            .map(project_date_button_models)
            .unwrap_or_default()
    }

    pub fn edit_date_input<S: KeyValueStorage>(&mut self, storage: &S, text: String) {
        self.date_input.edit(text);
        self.persist_view_state(storage);
    }

    pub fn clear_date_input<S: KeyValueStorage>(&mut self, storage: &S) {
        self.date_input.clear();
        self.persist_view_state(storage);
    }

    pub fn submit_date_input<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        input_mode: ListMode,
    ) -> Option<ComponentAction> {
        let current_logical_date = self
            .state()
            .and_then(ClientState::snapshot)
            .map(|snapshot| snapshot.logical_date.as_str())
            .map(str::to_owned)?;
        let action = component_action_from_date_input(
            &mut self.date_input,
            &current_logical_date,
            input_mode,
        );
        self.persist_view_state(storage);
        action
    }

    pub fn edit_task_name_filter<S: KeyValueStorage>(&mut self, storage: &S, text: String) {
        self.task_name_filter = text;
        self.persist_view_state(storage);
    }

    pub fn begin_server_effect(&mut self) {
        self.pending_server_effects = self
            .pending_server_effects
            .checked_add(1)
            .expect("pending server effect count must not overflow");
    }

    pub fn finish_server_effect(&mut self) {
        self.pending_server_effects = self
            .pending_server_effects
            .checked_sub(1)
            .expect("a pending server effect must exist before it finishes");
    }

    pub fn mount<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        wall_now_epoch_ms: i64,
    ) -> ClientEffect {
        if self.mounted {
            return ClientEffect::None;
        }
        self.mounted = true;
        let loaded_view_state = load_view_state(storage);
        let warning = loaded_view_state.warning().map(str::to_owned);
        let reload_after_bootstrap = warning.is_some();
        let restored_view_state = loaded_view_state.into_state();
        let (mut state, effect) = initialize_client(storage, wall_now_epoch_ms);
        if let Some(view_state) = restored_view_state {
            self.date_input.edit(view_state.date_input_text.clone());
            self.task_name_filter = view_state.task_name_filter.clone();
            state.restore_view_state(&view_state);
        }
        state.set_view_state_warning(warning);
        if reload_after_bootstrap {
            state.require_list_after_bootstrap();
        }
        self.state = Some(state);
        self.refresh_state = background_state_for_effect(&effect).unwrap_or(RefreshState::Failed);
        effect
    }

    pub fn action<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        monotonic_now_ms: u64,
        action: ComponentAction,
    ) -> ClientEffect {
        if matches!(action, ComponentAction::RetryRefresh) {
            if self.refresh_state != RefreshState::Failed {
                return ClientEffect::None;
            }
            let effect = self
                .state
                .as_mut()
                .map_or(ClientEffect::None, ClientState::request_bootstrap);
            self.refresh_state =
                background_state_for_effect(&effect).unwrap_or(RefreshState::Failed);
            return effect;
        }
        if matches!(&action, ComponentAction::SetRepetitionSkip(_))
            && self.server_effect_in_flight()
        {
            return ClientEffect::None;
        }
        if self.server_actions_blocked() && action_requires_server(self.state(), &action) {
            return ClientEffect::None;
        }
        if let ComponentAction::SelectRhoDate(day) = &action {
            self.date_input.edit(day.format("%Y/%-m/%-d").to_string());
        }
        let should_persist = !matches!(action, ComponentAction::Tick { .. });
        let selecting_load_date = matches!(action, ComponentAction::SelectLoadDate(_));
        let Some(state) = self.state.as_mut() else {
            return ClientEffect::None;
        };
        let previous_session_count = state.sessions().len();
        let previous_tab = state.active_tab();
        let effect = reduce_component_action_at(state, storage, monotonic_now_ms, action);
        if previous_tab
            .returns_to_list_after_session_removal(previous_session_count, state.sessions().len())
            && state.active_tab() == ActiveTab::List
        {
            self.date_input.clear();
        }
        if let (true, ClientEffect::ListTasks { request, .. }) = (selecting_load_date, &effect) {
            let has_date_button = state
                .date_buttons()
                .iter()
                .any(|button| button.logical_date == request.logical_date);
            self.date_input
                .edit(load_date_input_text(&request.logical_date, has_date_button));
        }
        if matches!(
            &effect,
            ClientEffect::Bootstrap { .. }
                | ClientEffect::ListTasks { .. }
                | ClientEffect::ListCompletedTasks { .. }
                | ClientEffect::ListAllTasks { .. }
        ) && matches!(
            self.refresh_state,
            RefreshState::Bootstrap(_) | RefreshState::List(_)
        ) {
            self.refresh_state = RefreshState::Fresh;
        }
        if should_persist {
            self.persist_view_state(storage);
        }
        effect
    }

    pub(crate) fn start_session_from_list<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        monotonic_now_ms: u64,
        task: SessionTask,
        is_leaf: bool,
    ) -> ClientEffect {
        let previous_session_count = self.state().map_or(0, |state| state.sessions().len());
        let effect = self.action(
            storage,
            monotonic_now_ms,
            ComponentAction::AddSession { task, is_leaf },
        );
        let current_session_count = self.state().map_or(0, |state| state.sessions().len());
        reset_task_name_filter_after_session_add(
            &mut self.task_name_filter,
            previous_session_count,
            current_session_count,
        );
        self.persist_view_state(storage);
        effect
    }

    pub fn apply_response_at<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        response: ClientResponse,
        received_at_epoch_ms: i64,
    ) -> ClientEffect {
        if matches!(&response, ClientResponse::CompleteSession { .. }) {
            if let Some(state) = self.state.as_mut() {
                state.tick(received_at_epoch_ms);
            }
        }
        self.apply_response(storage, response)
    }

    pub fn apply_response<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        response: ClientResponse,
    ) -> ClientEffect {
        let persist_view = !matches!(&response, ClientResponse::RhoHistory { .. });
        let created_name = match &response {
            ClientResponse::CreateTask {
                request_id,
                result: Ok(_),
            } => self
                .state
                .as_ref()
                .and_then(|state| state.pending_create_task(*request_id))
                .map(|request| request.name.clone()),
            _ => None,
        };
        let refresh_result = match (&self.refresh_state, &response) {
            (
                RefreshState::Bootstrap(expected),
                ClientResponse::Bootstrap { request_id, result },
            ) if expected == request_id => Some(result.is_ok()),
            (
                RefreshState::List(expected),
                ClientResponse::ListTasks {
                    request_id, result, ..
                },
            ) if expected == request_id => Some(result.is_ok()),
            (
                RefreshState::List(expected),
                ClientResponse::ListCompletedTasks {
                    request_id, result, ..
                },
            ) if expected == request_id => Some(result.is_ok()),
            _ => None,
        };
        let background_load_response = matches!(
            &response,
            ClientResponse::LoadBand { request_id, .. }
                | ClientResponse::RhoHistory { request_id, .. }
                if self.background_load_request_id == Some(*request_id)
        );
        let background_load = refresh_result.is_some()
            || matches!(&response, ClientResponse::ListAllTasks { .. })
            || background_load_response;
        if background_load_response {
            self.background_load_request_id = None;
        }
        let background_list = matches!(
            (&self.refresh_state, &response),
            (
                RefreshState::List(expected),
                ClientResponse::ListTasks { request_id, .. }
            ) if expected == request_id
        ) || matches!(
            (&self.refresh_state, &response),
            (
                RefreshState::List(expected),
                ClientResponse::ListCompletedTasks { request_id, .. }
            ) if expected == request_id
        );
        let effect = self.state.as_mut().map_or(ClientEffect::None, |state| {
            let previous_tab = state.active_tab();
            let previous_session_count = state.sessions().len();
            let effect = apply_response(state, storage, response, background_list);
            relock_after_first_session_added(state, previous_session_count);
            let effect =
                switch_to_list_after_last_session_removed(state, previous_session_count, effect);
            if previous_tab.returns_to_list_after_session_removal(
                previous_session_count,
                state.sessions().len(),
            ) && state.active_tab() == ActiveTab::List
            {
                self.date_input.clear();
            }
            effect
        });
        if background_load {
            if let ClientEffect::LoadBand { request_id }
            | ClientEffect::RhoHistory { request_id, .. } = &effect
            {
                self.background_load_request_id = Some(*request_id);
            }
        }
        if let Some(name) = created_name {
            let name = super::task_name::display_task_name(&name);
            self.create_name.clear();
            self.create_minutes.clear();
            self.creation_day = TaskCreationDay::default();
            self.create_success = Some(format!("「{name}」を作成しました。"));
        }
        if let Some(succeeded) = refresh_result {
            self.refresh_state = if succeeded {
                if matches!(
                    effect,
                    ClientEffect::ListTasks { .. } | ClientEffect::ListCompletedTasks { .. }
                ) {
                    background_state_for_effect(&effect).unwrap_or(RefreshState::Failed)
                } else {
                    RefreshState::Fresh
                }
            } else {
                RefreshState::Failed
            };
        }
        if persist_view {
            self.persist_view_state(storage);
        }
        effect
    }

    pub fn effect_is_background(&self, effect: &ClientEffect) -> bool {
        matches!(effect, ClientEffect::LoadBand { request_id } | ClientEffect::RhoHistory { request_id, .. }
            if self.background_load_request_id == Some(*request_id))
            || matches!(effect, ClientEffect::ListAllTasks { .. })
            || matches!(
                (self.refresh_state, effect),
                (RefreshState::Bootstrap(expected), ClientEffect::Bootstrap { request_id })
                    if expected == *request_id
            )
            || matches!(
                (self.refresh_state, effect),
                (RefreshState::List(expected), ClientEffect::ListTasks { request_id, .. })
                    if expected == *request_id
            )
            || matches!(
                (self.refresh_state, effect),
                (
                    RefreshState::List(expected),
                    ClientEffect::ListCompletedTasks { request_id, .. }
                ) if expected == *request_id
            )
    }

    fn persist_view_state<S: KeyValueStorage>(&mut self, storage: &S) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let Some(snapshot) = state.snapshot().cloned() else {
            return;
        };
        let list = if state.has_active_list() {
            state
                .selected_logical_date()
                .map(|logical_date| match state.list_mode() {
                    ListMode::Scheduled => StoredActiveList::Scheduled {
                        logical_date: logical_date.to_owned(),
                        rows: state.scheduled_rows().to_vec(),
                    },
                    ListMode::Completed => StoredActiveList::Completed {
                        logical_date: logical_date.to_owned(),
                        rows: state.completed_rows().to_vec(),
                        in_progress_actual_work_seconds: state
                            .completed_report()
                            .expect("active completed list has a report")
                            .in_progress_actual_work_seconds,
                        total_actual_work_seconds: state
                            .completed_report()
                            .expect("active completed list has a report")
                            .total_actual_work_seconds,
                        available_seconds: state
                            .completed_report()
                            .expect("active completed list has a report")
                            .available_seconds,
                        recorded_percentage: state
                            .completed_report()
                            .expect("active completed list has a report")
                            .recorded_percentage,
                    },
                })
        } else {
            None
        };
        let view_state = ViewState {
            selected_logical_date: state
                .selected_logical_date()
                .filter(|_| list.is_none())
                .map(str::to_owned),
            snapshot,
            list_mode: state.list_mode(),
            list,
            active_tab: state.active_tab(),
            task_name_filter: self.task_name_filter.clone(),
            date_input_text: self.date_input.text().to_owned(),
        };
        let warning = store_view_state(storage, &view_state)
            .err()
            .map(|_| "前回の画面状態を保存できませんでした。".to_owned());
        if let Some(state) = self.state.as_mut() {
            state.set_view_state_warning(warning);
        }
    }
}

pub(crate) fn project_date_button_models(state: &ClientState) -> Vec<DateButtonViewModel> {
    let selected = state
        .selected_logical_date()
        .filter(|_| state.list_selection() != ListSelection::All);
    project_date_buttons(state.date_buttons().iter().cloned(), selected)
}

fn background_state_for_effect(effect: &ClientEffect) -> Option<RefreshState> {
    match effect {
        ClientEffect::Bootstrap { request_id } => Some(RefreshState::Bootstrap(*request_id)),
        ClientEffect::ListTasks { request_id, .. } => Some(RefreshState::List(*request_id)),
        ClientEffect::ListCompletedTasks { request_id, .. } => {
            Some(RefreshState::List(*request_id))
        }
        _ => None,
    }
}

fn action_requires_server(state: Option<&ClientState>, action: &ComponentAction) -> bool {
    matches!(
        action,
        ComponentAction::SelectDate(_)
            | ComponentAction::SwitchListMode(_)
            | ComponentAction::SelectLoadDate(_)
            | ComponentAction::SelectRhoDate(_)
            | ComponentAction::RefreshLoad
            | ComponentAction::AutoSession
            | ComponentAction::TimedAutoSession(_)
            | ComponentAction::SetRepetitionSkip(_)
            | ComponentAction::DeferTask { .. }
            | ComponentAction::CreateTask(_)
            | ComponentAction::DiscardSession(_)
            | ComponentAction::RecordSession(_)
            | ComponentAction::CompleteWorkSlice(_)
            | ComponentAction::CompleteSession(_)
            | ComponentAction::CompleteSessionWithoutRecording(_)
            | ComponentAction::ConfirmCompletionConflict(_)
    ) || matches!(action, ComponentAction::SwitchTab(ActiveTab::List))
        && state.is_some_and(|state| {
            state.active_tab() != ActiveTab::List && state.list_mode() == ListMode::Completed
        })
}

pub(crate) fn reduce_component_action_at<S: KeyValueStorage>(
    state: &mut ClientState,
    storage: &S,
    monotonic_now_ms: u64,
    action: ComponentAction,
) -> ClientEffect {
    state.observe_carry_lock_time(monotonic_now_ms);
    match action {
        ComponentAction::EnableCarryLock => return state.enable_carry_lock(storage),
        ComponentAction::ArmCarryLock => return state.arm_carry_lock(monotonic_now_ms),
        ComponentAction::RelockCarryLock => return state.relock_carry_lock(),
        ComponentAction::DisableCarryLock => return state.disable_carry_lock(storage),
        _ => {}
    }
    if is_carry_lock_mutation(&action) && !state.authorize_carry_lock_mutation(monotonic_now_ms) {
        return ClientEffect::None;
    }
    let previous_session_count = state.sessions().len();
    let effect = match action {
        ComponentAction::RetryRefresh => ClientEffect::None,
        ComponentAction::SwitchTab(tab) => state.switch_tab(tab),
        ComponentAction::Tick { wall_now_epoch_ms } => state.tick(wall_now_epoch_ms),
        ComponentAction::SelectDate(logical_date) => state.select_logical_date(&logical_date),
        ComponentAction::SwitchListMode(mode) => state.switch_list_mode(mode),
        ComponentAction::SelectLoadDate(logical_date) => {
            state.switch_tab(ActiveTab::List);
            state.select_logical_date(&logical_date)
        }
        ComponentAction::SelectRhoDate(day) => state.select_logical_date(&day.to_string()),
        ComponentAction::RefreshLoad => state.refresh_list_and_load(),
        ComponentAction::SelectAllTasks => state.select_all_tasks(),
        ComponentAction::RetryAllTasks => state.retry_all_tasks(),
        ComponentAction::CreateTask(request) => state.request_create_task(storage, request),
        ComponentAction::AutoSession => state.request_auto_session(),
        ComponentAction::TimedAutoSession(max_minutes) => {
            state.request_auto_session_with_minutes(Some(max_minutes))
        }
        ComponentAction::SetRepetitionSkip(request) => {
            state.request_repetition_skip(storage, request)
        }
        ComponentAction::DeferTask {
            task_id,
            expected_plan,
        } => {
            let Some(selected_logical_date) = state.selected_logical_date().map(str::to_owned)
            else {
                return ClientEffect::None;
            };
            state.request_defer_task(storage, &task_id, &selected_logical_date, expected_plan)
        }
        ComponentAction::AddSession { task, is_leaf } => {
            let session_count = state.sessions().len();
            let effect = state.add_session_from_list_task(storage, &task, is_leaf);
            if state.sessions().len() > session_count {
                state.switch_tab(ActiveTab::Session);
            }
            effect
        }
        ComponentAction::RestartSessionWithoutRecording(task_id) => {
            state.restart_session_without_recording(storage, &task_id)
        }
        ComponentAction::DiscardSession(task_id) => state.discard_session(storage, &task_id),
        ComponentAction::RecordSession(task_id) => state.begin_record_session(storage, &task_id),
        ComponentAction::CompleteWorkSlice(task_id) => {
            state.begin_complete_work_slice(storage, &task_id)
        }
        ComponentAction::CompleteSession(task_id) => {
            state.begin_complete_session(storage, &task_id)
        }
        ComponentAction::CompleteSessionWithoutRecording(task_id) => {
            state.begin_complete_session_without_recording(storage, &task_id)
        }
        ComponentAction::ResumeCompletionConflict(task_id) => {
            state.resume_completion_conflict(storage, &task_id)
        }
        ComponentAction::ConfirmCompletionConflict(task_id) => {
            state.confirm_completion_conflict(storage, &task_id)
        }
        ComponentAction::ConfirmRepositoryChecked => state.confirm_repository_checked(storage),
        ComponentAction::EnableCarryLock
        | ComponentAction::ArmCarryLock
        | ComponentAction::RelockCarryLock
        | ComponentAction::DisableCarryLock => ClientEffect::None,
    };
    relock_after_first_session_added(state, previous_session_count);
    switch_to_list_after_last_session_removed(state, previous_session_count, effect)
}

fn relock_after_first_session_added(state: &mut ClientState, previous_session_count: usize) {
    if previous_session_count == 0 && state.sessions().len() == 1 {
        state.relock_carry_lock();
    }
}

fn switch_to_list_after_last_session_removed(
    state: &mut ClientState,
    previous_session_count: usize,
    effect: ClientEffect,
) -> ClientEffect {
    if state
        .active_tab()
        .returns_to_list_after_session_removal(previous_session_count, state.sessions().len())
    {
        // Replace the mutation's list refresh before dispatching any server request.
        state.show_today_schedule()
    } else {
        effect
    }
}

fn is_carry_lock_mutation(action: &ComponentAction) -> bool {
    matches!(
        action,
        ComponentAction::AutoSession
            | ComponentAction::TimedAutoSession(_)
            | ComponentAction::SetRepetitionSkip(_)
            | ComponentAction::DeferTask { .. }
            | ComponentAction::CreateTask(_)
            | ComponentAction::RestartSessionWithoutRecording(_)
            | ComponentAction::DiscardSession(_)
            | ComponentAction::RecordSession(_)
            | ComponentAction::CompleteWorkSlice(_)
            | ComponentAction::CompleteSession(_)
            | ComponentAction::CompleteSessionWithoutRecording(_)
            | ComponentAction::ResumeCompletionConflict(_)
            | ComponentAction::ConfirmCompletionConflict(_)
            | ComponentAction::ConfirmRepositoryChecked
    )
}
