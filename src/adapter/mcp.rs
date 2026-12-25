mod configured_repository;
use crate::adapter::gateway::free_time_manager::FreeTimeManager;
use crate::adapter::gateway::schronu_config::{load_schronu_config, SchronuConfig};
use crate::adapter::gateway::storage_lock::{
    LockMode, StorageLock, StorageLockError, StorageLockErrorKind,
};
use crate::application::interface::{FreeTimeManagerTrait, TaskRepositoryTrait};
use crate::application::repository_transaction::{
    run_repository_transaction, RepositoryTransactionError,
};
use crate::application::task_use_case::{ApplicationError, TaskFactory};
use chrono::{DateTime, Local};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

const MCP_LOCK_TIMEOUT: Duration = Duration::from_millis(100);

mod error;
mod handler;
mod input;
mod output;
mod protocol;
mod registry;

#[cfg(test)]
#[path = "mcp/list_tasks_pagination_contract_tests.rs"]
mod list_tasks_pagination_contract_tests;

use protocol::{
    error_response, initialize_response, initialized_notification_params_are_valid,
    invalid_params_response, tool_result_response, tools_list_response, validate_initialize_params,
    validate_request_envelope, LifecycleState,
};

pub struct McpServer<R> {
    repository: R,
    storage_directory: Option<PathBuf>,
    lifecycle_state: LifecycleState,
    repository_state_uncertain: bool,
    availability: DeferAvailability,
    configured_path: Option<OsString>,
}

struct DeferAvailability {
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    busy_time_slots_path: Option<PathBuf>,
    end_of_day_offset_minutes: i64,
}

impl DeferAvailability {
    fn from_config(config: SchronuConfig) -> Self {
        Self {
            policy: config.logical_date_time_policy(),
            busy_time_slots_path: Some(config.busy_time_slots_yaml_path),
            end_of_day_offset_minutes: config.end_of_day_offset_minutes,
        }
    }

    fn load(&self) -> Result<FreeTimeManager, String> {
        let mut free_time_manager = FreeTimeManager::new();
        free_time_manager.set_logical_date_time_policy(self.policy);
        let Some(path) = &self.busy_time_slots_path else {
            return Ok(free_time_manager);
        };
        let path_text = path.to_str().ok_or_else(|| {
            format!(
                "busy_time_slots_yaml_path must be valid UTF-8: {}",
                path.display()
            )
        })?;
        free_time_manager
            .load_busy_time_slots_from_file(path_text)
            .map_err(|error| error.to_string())?;
        Ok(free_time_manager)
    }

    #[cfg(test)]
    fn empty_for_tests() -> Self {
        Self {
            busy_time_slots_path: None,
            ..Self::from_config(SchronuConfig::default())
        }
    }
}

impl<R: TaskRepositoryTrait> McpServer<R> {
    pub fn with_storage_directory(repository: R, storage_directory: impl Into<PathBuf>) -> Self {
        Self {
            repository,
            storage_directory: Some(storage_directory.into()),
            lifecycle_state: LifecycleState::Uninitialized,
            repository_state_uncertain: false,
            availability: DeferAvailability::from_config(SchronuConfig::default()),
            configured_path: None,
        }
    }

    pub fn with_config_path(mut self, configured_path: Option<OsString>) -> Result<Self, String> {
        let config = load_schronu_config(configured_path.clone())?;
        self.availability = DeferAvailability::from_config(config);
        self.configured_path = configured_path;
        Ok(self)
    }

    #[cfg(test)]
    fn new(repository: R) -> Self {
        Self {
            repository,
            storage_directory: None,
            lifecycle_state: LifecycleState::Uninitialized,
            repository_state_uncertain: false,
            availability: DeferAvailability::empty_for_tests(),
            configured_path: None,
        }
    }

    pub fn handle_request(&mut self, request: Value) -> Option<Value> {
        let (method, id) = match validate_request_envelope(&request) {
            Ok(envelope) => envelope,
            Err(id) => return Some(error_response(id, -32600, "Invalid Request")),
        };
        let Some(id) = id else {
            if method == "notifications/initialized"
                && self.lifecycle_state == LifecycleState::InitializeResponded
                && initialized_notification_params_are_valid(&request)
            {
                self.lifecycle_state = LifecycleState::Initialized;
            }
            return None;
        };

        match method.as_str() {
            "initialize" if self.lifecycle_state == LifecycleState::Uninitialized => {
                if let Err(error) = validate_initialize_params(&request) {
                    return Some(invalid_params_response(id, error));
                }
                self.lifecycle_state = LifecycleState::InitializeResponded;
                Some(initialize_response(id))
            }
            "initialize" => Some(error_response(id, -32600, "Invalid Request")),
            "tools/list" if self.lifecycle_state != LifecycleState::Initialized => {
                Some(error_response(id, -32002, "Server not initialized"))
            }
            "tools/list" => Some(tools_list_response(id, registry::tool_definitions())),
            "tools/call" if self.lifecycle_state != LifecycleState::Initialized => {
                Some(error_response(id, -32002, "Server not initialized"))
            }
            "tools/call" if self.repository_state_uncertain => {
                Some(repository_state_uncertain_response(id))
            }
            "tools/call" => Some(self.run_transaction_and_call(id, &request)),
            _ => Some(error_response(id, -32601, "Method not found")),
        }
    }

    fn run_transaction_and_call(&mut self, id: Value, request: &Value) -> Value {
        self.run_transaction_and_call_at(id, request, Local::now())
    }

    fn run_transaction_and_call_at(
        &mut self,
        id: Value,
        request: &Value,
        operation_now: DateTime<Local>,
    ) -> Value {
        let storage_directory = self.storage_directory.clone();
        let reloaded = match self.configured_path.as_ref() {
            Some(path) => match load_schronu_config(Some(path.clone())) {
                Ok(config) => Some(DeferAvailability::from_config(config)),
                Err(message) => {
                    return configuration_error_response(id, "SCHRONU_CONFIG_PATH", &message)
                }
            },
            None => None,
        };
        let availability = reloaded.as_ref().unwrap_or(&self.availability);
        let mut configured_repository = configured_repository::ConfiguredRepository::new(
            &mut self.repository,
            availability.policy,
        );
        match run_repository_transaction(
            &mut configured_repository,
            operation_now,
            || match storage_directory {
                Some(storage_directory) => StorageLock::acquire_with_timeout(
                    &storage_directory,
                    LockMode::Mcp,
                    MCP_LOCK_TIMEOUT,
                )
                .map(Some),
                None => Ok(None),
            },
            |repository| {
                let mut next_id = Uuid::new_v4;
                let mut factory = TaskFactory::new(operation_now, &mut next_id);
                let response = handler::call_tool(
                    repository,
                    id.clone(),
                    request,
                    operation_now,
                    &mut factory,
                    availability,
                );
                let should_save = handler::tool_call_succeeded_with_mutation(request, &response)
                    && repository
                        .has_pending_changes()
                        .map_err(ApplicationError::TaskTree)?;
                Ok::<_, ApplicationError>((response, should_save))
            },
        ) {
            Ok(response) => response,
            Err(RepositoryTransactionError::Lock(error)) => {
                repository_lock_error_response(id, &error)
            }
            Err(RepositoryTransactionError::Load(error)) => {
                repository_load_error_response(id, &error.to_string())
            }
            Err(RepositoryTransactionError::Operation(error)) => {
                internal_error_response(id, &error.to_string())
            }
            Err(RepositoryTransactionError::SaveFailed(error))
            | Err(RepositoryTransactionError::StateUncertain(error)) => {
                self.repository_state_uncertain = true;
                repository_save_error_response(id, &error.to_string())
            }
        }
    }
}

fn repository_save_error_response(id: Value, message: &str) -> Value {
    tool_result_response(
        id,
        json!({
            "error": {
                "code": "repository_save_failed",
                "message": message
            }
        }),
        true,
    )
}

fn repository_load_error_response(id: Value, message: &str) -> Value {
    tool_result_response(
        id,
        json!({
            "error": {
                "code": "repository_load_failed",
                "message": message,
                "recovery": "repair_repository"
            }
        }),
        true,
    )
}

fn repository_lock_error_response(id: Value, error: &StorageLockError) -> Value {
    let (code, recovery) = match error.kind() {
        StorageLockErrorKind::Contended => ("repository_lock_contended", "retry"),
        StorageLockErrorKind::Io => ("repository_lock_failed", "inspect_storage"),
    };
    let mut structured_error = json!({
        "code": code,
        "message": error.to_string(),
        "recovery": recovery,
    });
    if let Some(holder_metadata) = error.holder_metadata() {
        structured_error["holder_metadata"] = Value::String(holder_metadata.to_string());
    }
    tool_result_response(id, json!({"error": structured_error}), true)
}

fn repository_state_uncertain_response(id: Value) -> Value {
    tool_result_response(
        id,
        json!({
            "error": {
                "code": "repository_state_uncertain",
                "message": "Repository state is uncertain after a save failure; restart the server before making another tool call",
                "recovery": "restart_server"
            }
        }),
        true,
    )
}

fn configuration_error_response(id: Value, field: &str, message: &str) -> Value {
    tool_result_response(
        id,
        json!({"error": {"code": "configuration_error", "field": field, "message": message}}),
        true,
    )
}

fn internal_error_response(id: Value, message: &str) -> Value {
    tool_result_response(
        id,
        json!({
            "error": {
                "code": "internal_error",
                "message": message
            }
        }),
        true,
    )
}

#[cfg(test)]
mod output_contract_tests;
#[cfg(test)]
mod protocol_contract_tests;
#[cfg(test)]
mod repetition_pending_contract_tests;
#[cfg(test)]
mod task_name_contract_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tool_contract_tests;

#[cfg(test)]
mod day_start_contract_tests;
