#[cfg(test)]
mod all_tasks_performance_tests;
#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
mod carry_lock_view;
#[cfg(test)]
mod carry_lock_view_tests;
#[cfg(test)]
mod completed_report_view_tests;
mod component;
#[cfg(test)]
mod component_all_tasks_tests;
#[cfg(all(feature = "web", target_arch = "wasm32"))]
mod component_dispatch;
#[cfg(any(
    all(test, feature = "web"),
    all(feature = "web", target_arch = "wasm32")
))]
mod component_models;
#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
mod component_runtime;
#[cfg(test)]
mod component_tests;
pub(crate) mod create_task_view;
mod date_navigation;
#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
mod effect_dispatcher;
#[cfg(test)]
mod effect_dispatcher_tests;
#[cfg(feature = "server")]
mod environment_web_operations;
pub(crate) mod list_view;
#[cfg(test)]
mod list_view_tests;
pub(crate) mod load_view;
mod load_view_format;
#[cfg(all(feature = "web", target_arch = "wasm32"))]
mod long_press_browser;
#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
mod long_press_controller;
#[cfg(test)]
mod long_press_controller_tests;
mod obsidian;
#[cfg(all(test, feature = "server"))]
mod obsidian_tests;
#[cfg(all(feature = "web", target_arch = "wasm32"))]
mod offline_host;
#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
mod offline_rho_view;
#[cfg(all(feature = "web", target_arch = "wasm32"))]
mod offline_storage;
#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
mod offline_sync;
#[cfg(all(feature = "web", target_arch = "wasm32"))]
mod offline_view;
#[cfg(test)]
mod projection_boundary_tests;
mod repetition_skip_view;
mod rho_graph;
mod rho_view;
mod routine_load_view;
#[cfg(test)]
mod routine_load_view_tests;
#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
mod session_links;
pub(crate) mod session_view;
#[cfg(test)]
mod session_view_tests;
mod task_id_copy;
mod task_name;
#[cfg(all(test, feature = "server"))]
mod timed_auto_session_tests;
mod timer_shortcut;
#[cfg(all(test, feature = "server"))]
mod timer_shortcut_tests;
#[cfg(test)]
mod view_test_support;
mod web_endpoint;

pub use component::app;
#[cfg(feature = "server")]
pub use environment_web_operations::web_worker_from_environment;
pub use web_endpoint::{
    auto_session, bootstrap, complete_session, complete_work_slice, create_task, defer_task,
    list_all_tasks, list_completed_tasks, list_tasks, load_band, prepare_offline, record_session,
    resolve_obsidian_search_uri, resolve_task_link, set_repetition_skip, sync_offline_operation,
    WebOperationResult,
};

#[cfg(test)]
mod read_endpoint_export_tests {
    #[test]
    fn appはall_task_server_functionを公開する() {
        let _endpoint = super::list_all_tasks;
    }

    #[test]
    fn appはband_server_functionを公開する() {
        let _endpoint = super::load_band;
    }
}
