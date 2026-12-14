#[cfg(feature = "benchmarking")]
#[doc(hidden)]
pub mod benchmarking;
pub mod completed_task_report;
pub mod daily_capacity;
pub mod flatten_use_case;
pub mod interface;
pub(crate) mod obsidian_search;
pub mod pack_use_case;
mod projected_recurrence;
pub mod repetition_skip;
pub mod repository_transaction;
pub mod routine_load;
mod schedule_source;
pub mod schedule_use_case;
mod scheduled_capacity;
mod scheduling_instrumentation;
#[cfg(all(test, feature = "benchmarking"))]
pub(crate) use scheduling_instrumentation::capture_schedule_metrics;
mod scheduling_policy;
pub mod session_progress;
pub(crate) mod task_link;
mod task_list;
pub(crate) mod task_name;
pub mod task_use_case;
mod task_view;

#[cfg(test)]
mod routine_load_contract_tests;

#[cfg(test)]
mod schedule_use_case_contract_tests;
#[cfg(test)]
mod session_progress_contract_tests;
#[cfg(test)]
mod task_name_contract_tests;
