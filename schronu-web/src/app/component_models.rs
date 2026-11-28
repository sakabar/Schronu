use super::carry_lock_view::CarryLockViewModel;
use super::component_runtime::project_date_button_models;
use super::list_view::DateButtonViewModel;
use crate::client::state::{ActiveTab, AllTasksStatus, ClientState, ListMode, ListSelection};
use crate::client::view_projection::{
    project_all_tasks_by_deviation_with_timezone, project_list_rows_for_display,
    project_session_cards_for_display, project_visible_all_task_rows_with_timezone,
    ListRowViewModel, SessionCardViewModel,
};
use crate::{BandDay, CompletedTaskReport, RoutineLoadReport};

pub(crate) struct BrowserPageModel {
    pub active_tab: ActiveTab,
    pub buffer: Option<i128>,
    pub sessions: Vec<SessionCardViewModel>,
    pub rows: Vec<ListRowViewModel>,
    pub now_epoch_ms: i64,
    pub completed_report: Option<CompletedTaskReport>,
    pub list_mode: ListMode,
    pub selected_logical_date: Option<String>,
    pub repetition_skip_sources: Vec<crate::RepetitionSkipSource>,
    pub skip_settings: Vec<super::repetition_skip_view::SkipSettingViewModel>,
    pub band_rows: Vec<BandDay>,
    pub routine_load_report: Option<RoutineLoadReport>,
    pub band_observed_at_epoch_ms: Option<i64>,
    pub band_loading: bool,
    pub band_error: Option<String>,
    pub has_more_rows: bool,
    pub matching_task_count: Option<usize>,
    pub list_selection: ListSelection,
    pub all_tasks_status: AllTasksStatus,
    pub all_tasks_failure: Option<String>,
    pub active_task_ids: Vec<String>,
    pub dates: Vec<DateButtonViewModel>,
    pub warnings: Vec<String>,
    pub safety_warning: Option<&'static str>,
    pub display_error: Option<String>,
    pub global_blocked: bool,
    pub can_confirm: bool,
    pub auto_session_in_flight: bool,
    pub auto_session_empty: bool,
    pub carry_lock: CarryLockViewModel,
}

impl BrowserPageModel {
    #[cfg(test)]
    pub fn from_state(state: &ClientState) -> Self {
        Self::from_state_at(state, 0, "", 500, false, &|_| {
            Some(crate::client::local_time::JAPAN_UTC_OFFSET_MINUTES)
        })
    }

    pub fn from_state_at(
        state: &ClientState,
        monotonic_now_ms: u64,
        all_task_filter: &str,
        all_tasks_visible_limit: usize,
        deviation_order: bool,
        offset_at: &dyn Fn(i64) -> Option<i32>,
    ) -> Self {
        let (rows, has_more_rows, matching_task_count) =
            if state.list_selection() == ListSelection::All {
                state
                    .all_task_rows()
                    .map(|rows| {
                        let project = if deviation_order {
                            project_all_tasks_by_deviation_with_timezone
                        } else {
                            project_visible_all_task_rows_with_timezone
                        };
                        let projection = project(
                            rows,
                            all_task_filter,
                            all_tasks_visible_limit,
                            Some(offset_at),
                        );
                        (
                            projection.rows,
                            projection.has_more,
                            Some(projection.matching_task_count),
                        )
                    })
                    .unwrap_or((Vec::new(), false, None))
            } else if state.has_scheduled_list() {
                (project_list_rows_for_display(state, offset_at), false, None)
            } else {
                (Vec::new(), false, None)
            };
        Self {
            now_epoch_ms: state.tick_now_epoch_ms(),
            active_tab: state.active_tab(),
            buffer: state.display_buffer_seconds(),
            sessions: project_session_cards_for_display(state, offset_at),
            rows,
            completed_report: project_active_completed_report(state),
            list_mode: state.list_mode(),
            selected_logical_date: state.selected_logical_date().map(str::to_owned),
            repetition_skip_sources: state.repetition_skip_sources().to_vec(),
            skip_settings: super::repetition_skip_view::skip_settings(
                state.repetition_skip_sources(),
                offset_at,
            ),
            band_rows: state.band_rows().to_vec(),
            routine_load_report: state.routine_load_report().cloned(),
            band_observed_at_epoch_ms: state.band_observed_at_epoch_ms(),
            band_loading: state.band_loading(),
            band_error: state.band_error().map(str::to_owned),
            has_more_rows,
            matching_task_count,
            list_selection: state.list_selection(),
            all_tasks_status: state.all_tasks_status(),
            all_tasks_failure: state.all_tasks_failure_message().map(str::to_owned),
            active_task_ids: state
                .sessions()
                .iter()
                .map(|session| session.task_id.clone())
                .collect(),
            dates: project_date_button_models(state),
            warnings: state.all_storage_warnings(),
            safety_warning: state.mutation_safety_warning(),
            display_error: state
                .display_error()
                .map(|error| error.message().to_owned()),
            global_blocked: state.mutation_globally_blocked(),
            can_confirm: state.can_confirm_repository_checked(),
            auto_session_in_flight: state.auto_session_in_flight(),
            auto_session_empty: state.auto_session_empty(),
            carry_lock: CarryLockViewModel::new(state.carry_lock_mode(), monotonic_now_ms),
        }
    }
}

pub(super) fn project_active_completed_report(state: &ClientState) -> Option<CompletedTaskReport> {
    state
        .has_completed_list()
        .then(|| state.completed_report().cloned())
        .flatten()
}

#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub(crate) fn browser_now_epoch_ms() -> i64 {
    js_sys::Date::now() as i64
}

#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub(crate) fn browser_monotonic_now_ms() -> u64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map(|performance| performance.now() as u64)
        .expect("browser Performance API must be available")
}
