#![cfg(unix)]

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, TimeZone, Timelike, Weekday};
use schronu::adapter::gateway::storage_lock::{LockMode, StorageLock};
use schronu::adapter::gateway::task_repository::TaskRepository;
use schronu::application::interface::TaskRepositoryTrait;
use schronu::entity::task::{Status, TaskAttr, TaskHandle};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[path = "support/persistent_storage.rs"]
mod persistent_storage;

use persistent_storage::persistent_storage_bytes_excluding_process_lock as persistent_storage_bytes;

fn new_test_task_handle(name: &str) -> TaskHandle {
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQUENCE: AtomicU64 = AtomicU64::new(1);
    let id = Uuid::from_u128(u128::from(SEQUENCE.fetch_add(1, Ordering::Relaxed)));
    let now: DateTime<Local> = Local.with_ymd_and_hms(2026, 8, 19, 0, 0, 0).unwrap();
    TaskHandle::with_identity(name, id, now).unwrap()
}

fn seed_routine_task(
    storage_directory: &Path,
    start_hour: u32,
    deadline_hour: u32,
) -> (String, DateTime<Local>, DateTime<Local>) {
    let now = Local::now().with_nanosecond(0).unwrap();
    let start_date = now.date_naive().pred_opt().unwrap();
    let start = local_time(start_date, start_hour, 0);
    let deadline = local_time(start_date, deadline_hour, 0);
    let parent_id = Uuid::new_v4();
    let parent = TaskHandle::with_identity("stdio routine parent", parent_id, now).unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent
        .set_repetition_start_time_opt(Some(start.time()))
        .unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(deadline.time()))
        .unwrap();
    let child_id = Uuid::new_v4();
    let mut child_attr = TaskAttr::with_identity("stdio routine child", child_id, now);
    child_attr.set_deadline_time_opt(Some(deadline)).unwrap();
    child_attr.set_start_time(start);
    child_attr.set_orig_status(Status::Pending);
    parent.create_child(child_attr).unwrap();

    let mut repository = TaskRepository::new(storage_directory.to_str().unwrap());
    repository.sync_clock(now).unwrap();
    repository.load().unwrap();
    repository.start_new_project(parent).unwrap();
    repository.save().unwrap();

    (child_id.to_string(), deadline, start)
}

fn seed_defer_task(storage_directory: &Path, deadline: Option<DateTime<Local>>) -> String {
    let now = Local::now();
    let mut repository = TaskRepository::new(storage_directory.to_str().unwrap());
    repository.sync_clock(now).unwrap();
    repository.load().unwrap();
    let task_id = Uuid::new_v4();
    let task = TaskHandle::with_identity("date defer task", task_id, now).unwrap();
    task.set_deadline_time_opt(deadline).unwrap();
    repository.start_new_project(task).unwrap();
    repository.save().unwrap();
    task_id.to_string()
}

fn local_time(date: NaiveDate, hour: u32, minute: u32) -> DateTime<Local> {
    date.and_hms_opt(hour, minute, 0)
        .unwrap()
        .and_local_timezone(Local)
        .single()
        .unwrap()
}

fn seed_projects(storage_directory: &Path, count: usize) {
    let now = Local::now().with_nanosecond(0).unwrap();
    let mut repository = TaskRepository::new(storage_directory.to_str().unwrap());
    repository.sync_clock(now).unwrap();
    repository.load().unwrap();
    for index in 0..count {
        repository
            .start_new_project(new_test_task_handle(&format!("page-task-{index:03}")))
            .unwrap();
    }
    repository.save().unwrap();
}

struct TestStorageDirectory {
    root: PathBuf,
    path: PathBuf,
    config_path: PathBuf,
}

impl TestStorageDirectory {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "schronu-mcp-stdio-test-{}",
            Uuid::new_v4().hyphenated()
        ));
        let path = root.join("storage");
        fs::create_dir_all(&path).unwrap();
        let busy_time_slots_path = root.join("busy_time_slots.yaml");
        fs::write(&busy_time_slots_path, empty_busy_time_slots_yaml()).unwrap();
        let config_path = root.join("schronu.yaml");
        fs::write(
            &config_path,
            format!(
                "busy_time_slots_yaml_path: {}\n",
                busy_time_slots_path.display()
            ),
        )
        .unwrap();
        Self {
            root,
            path,
            config_path,
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn busy_time_slots_path(&self) -> PathBuf {
        self.root.join("busy_time_slots.yaml")
    }

    fn write_busy_time_slots(&self, slots: impl Fn(Weekday) -> &'static str) {
        fs::write(self.busy_time_slots_path(), busy_time_slots_yaml(slots)).unwrap();
    }

    fn cli_command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_schronu"));
        command
            .env("SCHRONU_STORAGE_DIR", self.path())
            .env("SCHRONU_CONFIG_PATH", &self.config_path);
        command
    }
}

fn empty_busy_time_slots_yaml() -> String {
    busy_time_slots_yaml(|_| " []\n")
}

fn busy_time_slots_yaml(slots: impl Fn(Weekday) -> &'static str) -> String {
    let mut yaml = String::from("days_of_week:\n");
    for day_of_week in [
        Weekday::Mon,
        Weekday::Tue,
        Weekday::Wed,
        Weekday::Thu,
        Weekday::Fri,
        Weekday::Sat,
        Weekday::Sun,
    ] {
        yaml.push_str(&format!(
            "  - day_of_week: {day_of_week}\n    busy_time_slots:{}",
            slots(day_of_week),
        ));
    }
    yaml
}

impl Drop for TestStorageDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[cfg(unix)]
struct PermissionRestoreGuard {
    path: PathBuf,
    original: fs::Permissions,
}

#[cfg(unix)]
impl PermissionRestoreGuard {
    fn set_mode(path: &Path, mode: u32) -> Self {
        use std::os::unix::fs::PermissionsExt;

        let original = fs::metadata(path).unwrap().permissions();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        Self {
            path: path.to_path_buf(),
            original,
        }
    }
}

#[cfg(unix)]
impl Drop for PermissionRestoreGuard {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, self.original.clone());
    }
}

#[test]
fn mcp_stdio_stdoutにinitializeとtools_listのjson_rpc応答だけを出力する() {
    let storage = TestStorageDirectory::new();
    let mut child = spawn_mcp(storage.path());

    let requests = [
        json!({
            "jsonrpc": "2.0",
            "id": "initialize",
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "integration-test", "version": "1.0"}
            }
        }),
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
        json!({
            "jsonrpc": "2.0",
            "id": "tools-list",
            "method": "tools/list"
        }),
    ];
    {
        let stdin = child.stdin.as_mut().unwrap();
        for request in requests {
            writeln!(stdin, "{request}").unwrap();
        }
    }
    drop(child.stdin.take());

    let output = wait_with_output(child);
    assert_process_succeeded(&output);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let responses = stdout
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["jsonrpc"], "2.0");
    assert_eq!(responses[0]["id"], "initialize");
    assert_eq!(responses[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(responses[1]["jsonrpc"], "2.0");
    assert_eq!(responses[1]["id"], "tools-list");
    assert_eq!(
        responses[1]["result"]["tools"].as_array().unwrap().len(),
        11
    );
}

#[test]
fn mcp_stdio_壊れたjsonにparse_errorを返し次のrequestも処理する() {
    let storage = TestStorageDirectory::new();
    let mut child = spawn_mcp(storage.path());
    let initialize = json!({
        "jsonrpc": "2.0",
        "id": "initialize-after-parse-error",
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "integration-test", "version": "1.0"}
        }
    });
    let input = format!("not-json\n{initialize}\n");
    {
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
    }
    drop(child.stdin.take());

    let output = wait_with_output(child);
    assert_process_succeeded(&output);
    let responses = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["jsonrpc"], "2.0");
    assert_eq!(responses[0]["id"], serde_json::Value::Null);
    assert_eq!(responses[0]["error"]["code"], -32700);
    assert_eq!(responses[0]["error"]["message"], "Parse error");
    assert_eq!(responses[1]["id"], "initialize-after-parse-error");
    assert_eq!(responses[1]["result"]["protocolVersion"], "2025-06-18");
}

#[test]
fn mcp_stdio_不正なinitialize_request後も同一processで正常に初期化できる() {
    let storage = TestStorageDirectory::new();
    let mut child = spawn_mcp(storage.path());
    let requests = [
        json!({
            "jsonrpc": "2.0",
            "id": "invalid-initialize",
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "integration-test"}
            }
        }),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({
            "jsonrpc": "2.0",
            "id": "valid-initialize",
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "integration-test", "version": "1.0"}
            }
        }),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({
            "jsonrpc": "2.0",
            "id": "tools-after-valid-initialize",
            "method": "tools/list"
        }),
    ];
    {
        let stdin = child.stdin.as_mut().unwrap();
        for request in requests {
            writeln!(stdin, "{request}").unwrap();
        }
    }
    drop(child.stdin.take());

    let output = wait_with_output(child);
    assert_process_succeeded(&output);
    let responses = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses.len(), 3);
    assert_eq!(responses[0]["id"], "invalid-initialize");
    assert_eq!(responses[0]["error"]["code"], -32602);
    assert_eq!(responses[0]["error"]["message"], "Invalid params");
    assert!(responses[0]["error"]["data"]["field"]
        .as_str()
        .is_some_and(|field| !field.is_empty()));
    assert!(responses[0]["error"]["data"]["reason"]
        .as_str()
        .is_some_and(|reason| !reason.is_empty()));
    assert_eq!(responses[1]["id"], "valid-initialize");
    assert_eq!(responses[1]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(responses[2]["id"], "tools-after-valid-initialize");
    assert_eq!(
        responses[2]["result"]["tools"].as_array().unwrap().len(),
        11
    );
}

#[test]
fn mcp_stdio_initialized後のidle中はcliがlockを取得できる() {
    let storage = TestStorageDirectory::new();
    let mut mcp = McpSession::spawn(storage.path());

    mcp.initialize("idle");
    let lock = StorageLock::acquire(storage.path(), LockMode::Cli).unwrap();
    assert!(fs::read_to_string(lock.path())
        .unwrap()
        .contains("mode=cli"));
    drop(lock);

    assert_process_succeeded(&mcp.finish());
}

#[test]
fn mcp_stdio_lock競合時はload前にerrorを返し修復後に同一sessionで再試行できる() {
    let storage = TestStorageDirectory::new();
    let project_directory = storage.path().join("broken");
    fs::create_dir(&project_directory).unwrap();
    let project_yaml = project_directory.join("project.yaml");
    fs::write(&project_yaml, "project: [").unwrap();
    let mut mcp = McpSession::spawn(storage.path());
    mcp.initialize("lock-contention");

    let cli_lock = StorageLock::acquire(storage.path(), LockMode::Cli).unwrap();
    let contended = mcp.call_tool(
        "contended",
        "create_task",
        json!({"name": "must not be created while contended"}),
    );
    assert_structured_tool_error(
        &contended,
        "contended",
        "repository_lock_contended",
        "retry",
    );
    let holder_metadata = contended["result"]["structuredContent"]["error"]["holder_metadata"]
        .as_str()
        .unwrap();
    assert!(holder_metadata.contains("mode=cli"));
    assert_eq!(fs::read_to_string(&project_yaml).unwrap(), "project: [");

    drop(cli_lock);
    fs::remove_dir_all(&project_directory).unwrap();
    let retried = mcp.call_tool("retry-list", "list_tasks", json!({}));
    assert_eq!(retried["jsonrpc"], "2.0");
    assert_eq!(retried["id"], "retry-list");
    assert_eq!(retried["result"]["isError"], false);
    assert_eq!(
        retried["result"]["structuredContent"]["tasks"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let created = mcp.call_tool(
        "retry-create",
        "create_task",
        json!({"name": "created after lock release"}),
    );
    assert_eq!(created["result"]["isError"], false);

    assert_process_succeeded(&mcp.finish());
}

#[test]
fn mcp_stdio_短時間のlock引継ぎは同一request内で待って成功する() {
    let storage = TestStorageDirectory::new();
    let mut mcp = McpSession::spawn(storage.path());
    mcp.initialize("lock-handoff");

    let cli_lock = StorageLock::acquire(storage.path(), LockMode::Cli).unwrap();
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "lock-handoff",
        "method": "tools/call",
        "params": {"name": "list_tasks", "arguments": {}}
    }));
    match mcp.responses.recv_timeout(Duration::from_millis(20)) {
        Err(mpsc::RecvTimeoutError::Timeout) => {}
        Ok(response) => panic!("MCP returned before the transient lock was released: {response:?}"),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            panic!("MCP exited before the transient lock was released")
        }
    }
    drop(cli_lock);
    let response = mcp.read_response();

    assert_eq!(response["jsonrpc"], "2.0");
    assert_eq!(response["id"], "lock-handoff");
    assert_eq!(response["result"]["isError"], false);
    assert_process_succeeded(&mcp.finish());
}

#[test]
fn mcp_stdio_壊れたrepositoryはcallでerrorとなり修復後に同一sessionで再試行できる() {
    let storage = TestStorageDirectory::new();
    let project_directory = storage.path().join("broken");
    fs::create_dir(&project_directory).unwrap();
    fs::write(project_directory.join("project.yaml"), "project: [").unwrap();
    let mut mcp = McpSession::spawn(storage.path());
    mcp.initialize("broken-repository");

    let failed = mcp.call_tool("load-failure", "list_tasks", json!({}));
    assert_structured_tool_error(
        &failed,
        "load-failure",
        "repository_load_failed",
        "repair_repository",
    );

    fs::remove_dir_all(&project_directory).unwrap();
    let retried = mcp.call_tool("load-retry", "list_tasks", json!({}));
    assert_eq!(retried["jsonrpc"], "2.0");
    assert_eq!(retried["id"], "load-retry");
    assert_eq!(retried["result"]["isError"], false);

    assert_process_succeeded(&mcp.finish());
}

#[test]
fn mcp_stdio_duration範囲外の見積秒数は読込errorとなり修復後に同一sessionで再試行できる() {
    let storage = TestStorageDirectory::new();
    let project_directory = storage.path().join("oversized-estimate");
    fs::create_dir(&project_directory).unwrap();
    let project_yaml = project_directory.join("project.yaml");
    let original = format!(
        "project:\n  name: audit-task\n  id: 00000000-0000-4000-8000-000000000001\n  status: pending\n  deadline_time: '2026/12/31 23:59:59'\n  estimated_work_seconds: {}\n",
        i64::MAX
    );
    fs::write(&project_yaml, &original).unwrap();
    let mut mcp = McpSession::spawn(storage.path());
    mcp.initialize("duration-out-of-range");

    let failed = mcp.call_tool("duration-out-of-range", "list_tasks", json!({}));

    assert_structured_tool_error(
        &failed,
        "duration-out-of-range",
        "repository_load_failed",
        "repair_repository",
    );
    let message = failed["result"]["structuredContent"]["error"]["message"]
        .as_str()
        .unwrap();
    assert!(message.contains("project.estimated_work_seconds"));
    assert!(message.contains("deadline_pending_limit"));
    assert_eq!(fs::read_to_string(&project_yaml).unwrap(), original);

    fs::remove_dir_all(&project_directory).unwrap();
    let retried = mcp.call_tool("duration-retry", "list_tasks", json!({}));
    assert_eq!(retried["result"]["isError"], false);
    assert_process_succeeded(&mcp.finish());
}

#[test]
fn mcp_stdio_duration範囲外の見積更新は保存内容を変えず後続requestへ応答する() {
    let storage = TestStorageDirectory::new();
    let created = call_tool(
        storage.path(),
        "duration-update-create",
        "create_task",
        Some(json!({"name": "duration update target"})),
    );
    let task_id = created["result"]["structuredContent"]["task_id"]
        .as_str()
        .unwrap();
    let deadline = (Local::now() + chrono::Duration::days(1)).to_rfc3339();
    let deadline_update = call_tool(
        storage.path(),
        "duration-update-deadline",
        "update_task",
        Some(json!({"task_id": task_id, "deadline_time": deadline})),
    );
    assert_eq!(deadline_update["result"]["isError"], false);
    let project_yaml = fs::read_dir(storage.path())
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("project.yaml"))
        .find(|path| path.is_file())
        .unwrap();
    let before = fs::read(&project_yaml).unwrap();
    let mut mcp = McpSession::spawn(storage.path());
    mcp.initialize("duration-update");

    let failed = mcp.call_tool(
        "duration-update",
        "update_task",
        json!({"task_id": task_id, "estimated_work_seconds": i64::MAX}),
    );

    assert_eq!(failed["result"]["isError"], true);
    let message = failed["result"]["structuredContent"]["error"]["message"]
        .as_str()
        .unwrap();
    assert!(message.contains(task_id));
    assert!(message.contains("estimated_work_seconds"));
    assert!(message.contains("deadline_pending_limit"));
    assert_eq!(fs::read(&project_yaml).unwrap(), before);
    let retried = mcp.call_tool("duration-update-retry", "list_tasks", json!({}));
    assert_eq!(retried["result"]["isError"], false);
    assert_process_succeeded(&mcp.finish());
}

#[test]
fn mcp_stdio_日時減算範囲外の見積更新は保存内容を変えず後続requestへ応答する() {
    let storage = TestStorageDirectory::new();
    let created = call_tool(
        storage.path(),
        "datetime-update-create",
        "create_task",
        Some(json!({"name": "datetime update target"})),
    );
    let task_id = created["result"]["structuredContent"]["task_id"]
        .as_str()
        .unwrap();
    let deadline = (Local::now() + chrono::Duration::days(1)).to_rfc3339();
    let deadline_update = call_tool(
        storage.path(),
        "datetime-update-deadline",
        "update_task",
        Some(json!({"task_id": task_id, "deadline_time": deadline})),
    );
    assert_eq!(deadline_update["result"]["isError"], false);
    let project_yaml = fs::read_dir(storage.path())
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("project.yaml"))
        .find(|path| path.is_file())
        .unwrap();
    let before = fs::read(&project_yaml).unwrap();
    let mut mcp = McpSession::spawn(storage.path());
    mcp.initialize("datetime-update");

    let failed = mcp.call_tool(
        "datetime-update",
        "update_task",
        json!({
            "task_id": task_id,
            "estimated_work_seconds": 10_000_000_000_000_i64
        }),
    );

    assert_eq!(failed["result"]["isError"], true);
    let message = failed["result"]["structuredContent"]["error"]["message"]
        .as_str()
        .unwrap();
    assert!(message.contains(task_id));
    assert!(message.contains("estimated_work_seconds"));
    assert!(message.contains("datetime subtraction"));
    assert_eq!(fs::read(&project_yaml).unwrap(), before);
    let retried = mcp.call_tool("datetime-update-retry", "list_tasks", json!({}));
    assert_eq!(retried["result"]["isError"], false);
    assert_process_succeeded(&mcp.finish());
}

#[test]
fn cli_日時減算範囲外の見積更新はerrorとなり保存内容を変えない() {
    let storage = TestStorageDirectory::new();
    let created = call_tool(
        storage.path(),
        "cli-datetime-create",
        "create_task",
        Some(json!({"name": "cli datetime target"})),
    );
    let task_id = created["result"]["structuredContent"]["task_id"]
        .as_str()
        .unwrap();
    let deadline = (Local::now() + chrono::Duration::days(1)).to_rfc3339();
    let deadline_update = call_tool(
        storage.path(),
        "cli-datetime-deadline",
        "update_task",
        Some(json!({"task_id": task_id, "deadline_time": deadline})),
    );
    assert_eq!(deadline_update["result"]["isError"], false);
    let before = persistent_storage_bytes(storage.path());

    let output = storage
        .cli_command()
        .args(["予", &(10_000_000_000_000_i64 / 60).to_string()])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains(task_id), "stderr={stderr}");
    assert!(stderr.contains("estimated_work_seconds"));
    assert!(stderr.contains("datetime subtraction"));
    assert_eq!(persistent_storage_bytes(storage.path()), before);
}

#[test]
fn cli_duration範囲外の見積更新はerrorとなり保存内容を変えない() {
    let storage = TestStorageDirectory::new();
    let created = call_tool(
        storage.path(),
        "cli-duration-create",
        "create_task",
        Some(json!({"name": "cli duration target"})),
    );
    let task_id = created["result"]["structuredContent"]["task_id"]
        .as_str()
        .unwrap();
    let deadline = (Local::now() + chrono::Duration::days(1)).to_rfc3339();
    let deadline_update = call_tool(
        storage.path(),
        "cli-duration-deadline",
        "update_task",
        Some(json!({"task_id": task_id, "deadline_time": deadline})),
    );
    assert_eq!(deadline_update["result"]["isError"], false);
    let before = persistent_storage_bytes(storage.path());

    let output = storage
        .cli_command()
        .args(["予", &(i64::MAX / 60).to_string()])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains(task_id), "stderr={stderr}");
    assert!(stderr.contains("estimated_work_seconds"));
    assert!(stderr.contains("duration is outside"));
    assert_eq!(persistent_storage_bytes(storage.path()), before);
}

#[test]
fn cli_予約はduration範囲外の受理済み見積をerrorにし保存内容を変えない() {
    let storage = TestStorageDirectory::new();
    let created = call_tool(
        storage.path(),
        "cli-appointment-duration-create",
        "create_task",
        Some(json!({"name": "cli appointment duration target"})),
    );
    let task_id = created["result"]["structuredContent"]["task_id"]
        .as_str()
        .unwrap();
    let estimate = storage
        .cli_command()
        .args(["予", &(i64::MAX / 60).to_string()])
        .output()
        .unwrap();
    assert!(
        estimate.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&estimate.stderr)
    );
    let before = persistent_storage_bytes(storage.path());

    let appointment_time = Local::now().format("%H:%M").to_string();
    let output = storage
        .cli_command()
        .args(["約", &appointment_time])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains(task_id));
    assert!(stderr.contains("estimated_work_seconds"));
    assert!(stderr.contains("appointment_deadline"));
    assert_eq!(persistent_storage_bytes(storage.path()), before);
}

#[test]
fn cli_予約は日時加算範囲外をerrorにし保存内容を変えない() {
    let storage = TestStorageDirectory::new();
    let created = call_tool(
        storage.path(),
        "cli-appointment-datetime-create",
        "create_task",
        Some(json!({"name": "cli appointment datetime target"})),
    );
    let task_id = created["result"]["structuredContent"]["task_id"]
        .as_str()
        .unwrap();
    let estimate = storage
        .cli_command()
        .args(["予", &(10_000_000_000_000_i64 / 60).to_string()])
        .output()
        .unwrap();
    assert!(
        estimate.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&estimate.stderr)
    );
    let before = persistent_storage_bytes(storage.path());

    let appointment_time = Local::now().format("%H:%M").to_string();
    let output = storage
        .cli_command()
        .args(["約", &appointment_time])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains(task_id));
    assert!(stderr.contains("appointment_start_time"));
    assert!(stderr.contains("appointment_deadline"));
    assert!(stderr.contains("datetime addition"));
    assert_eq!(persistent_storage_bytes(storage.path()), before);
}

#[test]
fn mcp_stdio_親deadline伝搬は計算不能な子を特定し保存内容を変えない() {
    let storage = TestStorageDirectory::new();
    let created = call_tool(
        storage.path(),
        "descendant-create",
        "create_task",
        Some(json!({"name": "deadline parent"})),
    );
    let parent_id = created["result"]["structuredContent"]["task_id"]
        .as_str()
        .unwrap();
    let breakdown = call_tool(
        storage.path(),
        "descendant-breakdown",
        "breakdown_task",
        Some(json!({"parent_id": parent_id, "names": ["oversized child"]})),
    );
    let child_id = breakdown["result"]["structuredContent"]["task_ids"][0]
        .as_str()
        .unwrap();
    let estimate_update = call_tool(
        storage.path(),
        "descendant-estimate",
        "update_task",
        Some(json!({
            "task_id": child_id,
            "estimated_work_seconds": i64::MAX
        })),
    );
    assert_eq!(estimate_update["result"]["isError"], false);
    let before = persistent_storage_bytes(storage.path());
    let mut mcp = McpSession::spawn(storage.path());
    mcp.initialize("descendant-deadline");
    let deadline = (Local::now() + chrono::Duration::days(1)).to_rfc3339();

    let failed = mcp.call_tool(
        "descendant-deadline",
        "update_task",
        json!({"task_id": parent_id, "deadline_time": deadline}),
    );

    assert_eq!(failed["result"]["isError"], true);
    let message = failed["result"]["structuredContent"]["error"]["message"]
        .as_str()
        .unwrap();
    assert!(message.contains(child_id));
    assert!(message.contains("deadline_time"));
    assert!(message.contains("deadline_pending_limit"));
    assert_eq!(persistent_storage_bytes(storage.path()), before);
    let retried = mcp.call_tool("descendant-retry", "list_tasks", json!({}));
    assert_eq!(retried["result"]["isError"], false);
    assert_process_succeeded(&mcp.finish());
}

#[test]
fn persistent_storage_snapshotは深いtransaction階層を収集しroot_lockだけを除外する() {
    let storage = TestStorageDirectory::new();
    let staged_directory = storage
        .path()
        .join(".transactions")
        .join("transaction-id")
        .join("staged");
    fs::create_dir_all(&staged_directory).unwrap();
    fs::write(storage.path().join(".lock"), b"process lock").unwrap();
    fs::write(staged_directory.join("project.yaml"), b"deep bytes").unwrap();
    fs::write(staged_directory.join(".lock"), b"nested lock").unwrap();

    let snapshot = persistent_storage_bytes(storage.path());

    assert!(!snapshot.contains_key(Path::new(".lock")));
    assert_eq!(
        snapshot.get(Path::new(
            ".transactions/transaction-id/staged/project.yaml"
        )),
        Some(&b"deep bytes".to_vec())
    );
    assert_eq!(
        snapshot.get(Path::new(".transactions/transaction-id/staged/.lock")),
        Some(&b"nested lock".to_vec())
    );
}

#[test]
fn mcp_stdio_lock_symlinkはcallでstructured_errorとなり参照先を変更しない() {
    use std::os::unix::fs::symlink;

    let storage = TestStorageDirectory::new();
    let sentinel = storage.path().join("sentinel");
    let sentinel_content = "sentinel must not change\n";
    fs::write(&sentinel, sentinel_content).unwrap();
    let lock_path = storage.path().join(".lock");
    symlink(&sentinel, &lock_path).unwrap();
    let mut mcp = McpSession::spawn(storage.path());
    mcp.initialize("lock-symlink");

    let failed = mcp.call_tool("lock-symlink", "list_tasks", json!({}));
    assert_structured_tool_error(
        &failed,
        "lock-symlink",
        "repository_lock_failed",
        "inspect_storage",
    );
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), sentinel_content);
    assert!(fs::symlink_metadata(&lock_path)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(fs::read_link(&lock_path).unwrap(), sentinel);

    fs::remove_file(&lock_path).unwrap();
    let retried = mcp.call_tool("lock-symlink-retry", "list_tasks", json!({}));
    assert_eq!(retried["jsonrpc"], "2.0");
    assert_eq!(retried["id"], "lock-symlink-retry");
    assert_eq!(retried["result"]["isError"], false);
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), sentinel_content);
    assert_process_succeeded(&mcp.finish());
}

#[test]
fn mcp_stdio_10個のtoolをfilesystem上のrepositoryで実行し再起動後も保存内容を読む() {
    let storage = TestStorageDirectory::new();
    let create = call_tool(
        storage.path(),
        "create",
        "create_task",
        Some(json!({"name": "integration project", "estimated_work_seconds": 90})),
    );
    let parent_id = create["result"]["structuredContent"]["task_id"]
        .as_str()
        .unwrap()
        .to_string();

    let breakdown = call_tool(
        storage.path(),
        "breakdown",
        "breakdown_task",
        Some(json!({"parent_id": parent_id, "names": ["integration child"]})),
    );
    let child_id = breakdown["result"]["structuredContent"]["task_ids"][0]
        .as_str()
        .unwrap()
        .to_string();

    let focus = call_tool(storage.path(), "focus", "get_focus", None);
    assert_eq!(focus["result"]["isError"], false);
    assert!(focus["result"]["structuredContent"]
        .as_object()
        .unwrap()
        .contains_key("task"));

    let task = call_tool(
        storage.path(),
        "task",
        "get_task",
        Some(json!({"task_id": child_id})),
    );
    assert_eq!(
        task["result"]["structuredContent"]["task"]["name"],
        "integration child"
    );

    let tasks = call_tool(storage.path(), "tasks", "list_tasks", None);
    assert_eq!(
        tasks["result"]["structuredContent"]["tasks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let schedule = call_tool(storage.path(), "schedule", "get_schedule", None);
    assert!(schedule["result"]["structuredContent"]["schedule"].is_array());

    let pending_until = (Local::now() + chrono::Duration::hours(2))
        .with_nanosecond(0)
        .unwrap();
    let deferred = call_tool(
        storage.path(),
        "defer",
        "defer_task",
        Some(json!({
            "task_id": child_id,
            "pending_until": pending_until.to_rfc3339()
        })),
    );
    assert_eq!(deferred["result"]["isError"], false);

    let renamed = call_tool(
        storage.path(),
        "rename",
        "update_task",
        Some(json!({"task_id": child_id, "name": "  更新後のタスク  "})),
    );
    assert_eq!(renamed["result"]["isError"], false);

    let deadline = (Local::now() + chrono::Duration::days(10))
        .with_nanosecond(0)
        .unwrap();
    let updated = call_tool(
        storage.path(),
        "update",
        "update_task",
        Some(json!({
            "task_id": child_id,
            "estimated_work_seconds": 90,
            "deadline_time": deadline.to_rfc3339(),
            "category": "recovery"
        })),
    );
    assert_eq!(updated["result"]["isError"], false);

    let reloaded_child = call_tool(
        storage.path(),
        "reloaded-child",
        "get_task",
        Some(json!({"task_id": child_id})),
    );
    let reloaded_child = &reloaded_child["result"]["structuredContent"]["task"];
    assert_eq!(reloaded_child["name"], "  更新後のタスク  ");
    assert_eq!(reloaded_child["original_status"], "pending");
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(reloaded_child["pending_until"].as_str().unwrap())
            .unwrap(),
        pending_until.fixed_offset()
    );
    assert_eq!(reloaded_child["estimated_work_seconds"], 90);
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(reloaded_child["deadline_time"].as_str().unwrap())
            .unwrap(),
        deadline.fixed_offset()
    );
    assert_eq!(reloaded_child["project_category"], "recovery");

    let (routine_task_id, _, _) = seed_routine_task(storage.path(), 1, 5);
    let routine_deferred = call_tool_with_config(
        &storage,
        "defer-routine",
        "defer_routine_task",
        json!({"task_id": routine_task_id}),
    );
    assert_eq!(routine_deferred["result"]["isError"], false);

    let child_completed = call_tool(
        storage.path(),
        "complete-child",
        "complete_task",
        Some(json!({"task_id": child_id})),
    );
    assert_eq!(child_completed["result"]["isError"], false);
    let parent_completed = call_tool(
        storage.path(),
        "complete-parent",
        "complete_task",
        Some(json!({"task_id": parent_id})),
    );
    assert_eq!(parent_completed["result"]["isError"], false);

    let reloaded = call_tool(
        storage.path(),
        "reloaded-parent",
        "get_task",
        Some(json!({"task_id": parent_id})),
    );
    assert_eq!(
        reloaded["result"]["structuredContent"]["task"]["original_status"],
        "done"
    );
    assert_eq!(
        reloaded["result"]["structuredContent"]["task"]["estimated_work_seconds"],
        90
    );
}

#[test]
fn mcp_stdio_defer_routine_taskは再起動後も延期日時を保持する() {
    let storage = TestStorageDirectory::new();
    let (task_id, deadline, start) = seed_routine_task(storage.path(), 1, 5);
    storage.write_busy_time_slots(|_| {
        "\n      - start_time: '01:00'\n        duration_minutes: 240\n        name: recurring slot\n"
    });
    let before = persistent_storage_bytes(storage.path());
    let unavailable = call_tool_with_config(
        &storage,
        "defer-routine-unavailable",
        "defer_routine_task",
        json!({"task_id": task_id}),
    );
    let error = &unavailable["result"]["structuredContent"]["error"];
    assert_eq!(error["code"], "invalid_input");
    assert_eq!(error["field"], "busy_time_slot");
    assert_eq!(persistent_storage_bytes(storage.path()), before);

    storage.write_busy_time_slots(|_| {
        "\n      - start_time: '01:00'\n        duration_minutes: 60\n        name: recurring slot\n"
    });

    let deferred = call_tool_with_config(
        &storage,
        "defer-routine",
        "defer_routine_task",
        json!({"task_id": task_id}),
    );
    assert_eq!(deferred["result"]["isError"], false);

    let reloaded = call_tool(
        storage.path(),
        "routine-reloaded",
        "get_task",
        Some(json!({"task_id": task_id})),
    );
    let reloaded = &reloaded["result"]["structuredContent"]["task"];
    assert_eq!(reloaded["original_status"], "pending");
    let next_date = start.date_naive().checked_add_days(Days::new(7)).unwrap();
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(reloaded["deadline_time"].as_str().unwrap()).unwrap(),
        local_time(
            deadline
                .date_naive()
                .checked_add_days(Days::new(7))
                .unwrap(),
            5,
            0
        )
    );
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(reloaded["start_time"].as_str().unwrap()).unwrap(),
        local_time(next_date, 1, 0)
    );
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(reloaded["pending_until"].as_str().unwrap()).unwrap(),
        local_time(next_date, 2, 0)
    );
}

#[test]
fn mcp_stdio_defer_routine_taskは開始前の空きをpendingに保存する() {
    let storage = TestStorageDirectory::new();
    let (task_id, _, start) = seed_routine_task(storage.path(), 8, 10);
    storage.write_busy_time_slots(|_| {
        "\n      - start_time: '06:00'\n        duration_minutes: 115\n        name: recurring slot\n"
    });

    let deferred = call_tool_with_config(
        &storage,
        "defer-routine-before-start",
        "defer_routine_task",
        json!({"task_id": task_id}),
    );
    assert_eq!(deferred["result"]["isError"], false);

    let reloaded = call_tool(
        storage.path(),
        "routine-reloaded",
        "get_task",
        Some(json!({"task_id": task_id})),
    );
    let task = &reloaded["result"]["structuredContent"]["task"];
    let next_date = start.date_naive().checked_add_days(Days::new(7)).unwrap();
    assert_eq!(task["original_status"], "pending");
    for (field, expected) in [
        ("start_time", local_time(next_date, 8, 0)),
        ("deadline_time", local_time(next_date, 10, 0)),
        ("pending_until", local_time(next_date, 7, 55)),
    ] {
        assert_eq!(
            DateTime::parse_from_rfc3339(task[field].as_str().unwrap()).unwrap(),
            expected,
            "{field}"
        );
    }
}

#[test]
fn mcp_stdio_defer_taskの日付指定は最初の空きを保存して返す() {
    let storage = TestStorageDirectory::new();
    let task_id = seed_defer_task(storage.path(), None);
    let date = Local::now()
        .date_naive()
        .checked_add_days(Days::new(2))
        .unwrap();
    let next_date = date.succ_opt().unwrap();
    fs::write(
        &storage.config_path,
        "busy_time_slots_yaml_path: busy_time_slots.yaml\nend_of_day_offset_minutes: -360\n",
    )
    .unwrap();
    storage.write_busy_time_slots(|weekday| {
        if weekday == date.weekday() {
            "\n      - start_time: '06:00'\n        duration_minutes: 720\n        name: recurring slot\n"
        } else {
            "\n      - start_time: '06:00'\n        duration_minutes: 120\n        name: recurring slot\n"
        }
    });

    let deferred = call_tool_with_config(
        &storage,
        "defer-date",
        "defer_task",
        json!({
            "task_id": task_id,
            "pending_until_date": date.to_string(),
        }),
    );
    let stored = local_time(next_date, 8, 0).to_rfc3339();
    assert_eq!(deferred["result"]["isError"], false);
    assert_eq!(
        deferred["result"]["structuredContent"],
        json!({"task_id": task_id, "pending_until": stored})
    );

    let loaded = call_tool(
        storage.path(),
        "read-date",
        "get_task",
        Some(json!({"task_id": task_id})),
    );
    let task = &loaded["result"]["structuredContent"]["task"];
    assert_eq!(
        DateTime::parse_from_rfc3339(task["pending_until"].as_str().unwrap()).unwrap(),
        local_time(next_date, 8, 0),
    );
    assert_eq!(task["original_status"], "pending");
}

#[test]
fn mcp_stdio_defer_taskの日付指定は締切超過と空きなしを保存しない() {
    let storage = TestStorageDirectory::new();
    let date = Local::now()
        .date_naive()
        .checked_add_days(Days::new(2))
        .unwrap();
    fs::write(
        &storage.config_path,
        "busy_time_slots_yaml_path: busy_time_slots.yaml\nend_of_day_offset_minutes: -360\n",
    )
    .unwrap();
    let deadline_task = seed_defer_task(storage.path(), Some(local_time(date, 7, 0)));
    let no_deadline_task = seed_defer_task(storage.path(), None);

    for (id, task_id, slots) in [
        ("after-deadline", deadline_task, "\n      - start_time: '06:00'\n        duration_minutes: 120\n        name: recurring slot\n"),
        ("no-slots", no_deadline_task, "\n      - start_time: '06:00'\n        duration_minutes: 720\n        name: recurring slot\n"),
    ] {
        storage.write_busy_time_slots(|_| slots);
        let before = persistent_storage_bytes(storage.path());
        let deferred = call_tool_with_config(&storage, id, "defer_task", json!({
            "task_id": task_id,
            "pending_until_date": date.to_string(),
        }));
        assert_eq!(deferred["result"]["isError"], true);
        let error = &deferred["result"]["structuredContent"]["error"];
        assert_eq!(error["code"], "invalid_input");
        assert!(error["message"].as_str().is_some_and(|message| !message.is_empty()));
        assert_eq!(persistent_storage_bytes(storage.path()), before);
    }
}

#[test]
fn mcp_stdio_deferの固定予定設定エラーは日付と次周期だけで返す() {
    let storage = TestStorageDirectory::new();
    let date = Local::now()
        .date_naive()
        .checked_add_days(Days::new(2))
        .unwrap();
    let task_id = seed_defer_task(storage.path(), None);
    let (routine_id, _, _) = seed_routine_task(storage.path(), 1, 5);
    let before = persistent_storage_bytes(storage.path());
    let busy_path = storage.busy_time_slots_path();
    fs::remove_file(&busy_path).unwrap();

    for (tool, arguments) in [
        (
            "defer_task",
            json!({"task_id": task_id, "pending_until_date": date.to_string()}),
        ),
        ("defer_routine_task", json!({"task_id": routine_id})),
    ] {
        let deferred = call_tool_with_config(&storage, "config-error", tool, arguments);
        assert_eq!(deferred["result"]["isError"], true);
        let error = &deferred["result"]["structuredContent"]["error"];
        assert_eq!(error["code"], "configuration_error");
        assert_eq!(error["field"], "busy_time_slots_yaml_path");
        assert_eq!(persistent_storage_bytes(storage.path()), before);
    }

    let pending_until = local_time(date, 6, 0).to_rfc3339();
    let deferred = call_tool_with_config(
        &storage,
        "explicit-time",
        "defer_task",
        json!({
            "task_id": task_id,
            "pending_until": pending_until,
        }),
    );
    assert_eq!(deferred["result"]["isError"], false);
    assert_eq!(
        deferred["result"]["structuredContent"],
        json!({"task_id": task_id})
    );
}

#[test]
fn mcp_stdio_defer_taskは既定の固定予定ファイル欠落を設定エラーにする() {
    let storage = TestStorageDirectory::new();
    let date = Local::now()
        .date_naive()
        .checked_add_days(Days::new(2))
        .unwrap();
    let task_id = seed_defer_task(storage.path(), None);
    let working_directory = storage.root.join("work");
    fs::create_dir(&working_directory).unwrap();
    let input = json!({"task_id": task_id, "pending_until_date": date.to_string()});
    let child = mcp_command(storage.path())
        .current_dir(&working_directory)
        .spawn()
        .unwrap();
    let response = call_tool_in_process(child, "defer-default", "defer_task", Some(input.clone()));
    assert_eq!(response["result"]["isError"], true);
    assert_eq!(
        response["result"]["structuredContent"]["error"]["code"],
        "configuration_error"
    );

    fs::write(
        working_directory.join("schronu.yaml"),
        "busy_time_slots_yaml_path: ../Schronu-private/busy_time_slots.yaml\n",
    )
    .unwrap();
    let before = persistent_storage_bytes(storage.path());
    let child = mcp_command(storage.path())
        .current_dir(&working_directory)
        .env("SCHRONU_CONFIG_PATH", "schronu.yaml")
        .spawn()
        .unwrap();
    let response = call_tool_in_process(
        child,
        "defer-explicit-default-path",
        "defer_task",
        Some(input),
    );
    assert_eq!(
        response["result"]["structuredContent"]["error"]["code"],
        "configuration_error"
    );
    assert_eq!(persistent_storage_bytes(storage.path()), before);
}

#[test]
fn mcp_stdio_tools_call直前の現在時刻同期で期限切れpendingをtodoとして読む() {
    let storage = TestStorageDirectory::new();
    let pending_until = Local::now() + chrono::Duration::seconds(3);
    let mut repository = TaskRepository::new(storage.path().to_str().unwrap());
    repository.sync_clock(Local::now()).unwrap();
    let task = new_test_task_handle("pending across MCP idle time");
    let task_id = task.get_id().unwrap();
    task.set_start_time(Local::now() - chrono::Duration::hours(1))
        .unwrap();
    task.set_pending_until(pending_until).unwrap();
    task.set_orig_status(Status::Pending).unwrap();
    repository.start_new_project(task).unwrap();
    repository.save().unwrap();

    let mut mcp = McpSession::spawn(storage.path());
    mcp.initialize("clock-before-call");
    let initialized_at = Local::now();
    assert!(
        initialized_at < pending_until,
        "MCP初期化完了時点でpending_untilを過ぎています: initialized_at={initialized_at}, pending_until={pending_until}"
    );
    let remaining = (pending_until - initialized_at)
        .to_std()
        .expect("pending_untilはMCP初期化完了時刻より後であるべきです");
    thread::sleep(remaining + Duration::from_millis(50));
    let call_started_at = Local::now();
    assert!(
        call_started_at > pending_until,
        "tools/call開始前にpending_untilを過ぎていません: call_started_at={call_started_at}, pending_until={pending_until}"
    );
    let reloaded = mcp.call_tool(
        "get-expired-pending",
        "get_task",
        json!({"task_id": task_id.to_string()}),
    );

    assert_eq!(
        reloaded["result"]["structuredContent"]["task"]["original_status"],
        "pending"
    );
    assert_eq!(
        reloaded["result"]["structuredContent"]["task"]["status"],
        "todo"
    );
    assert_process_succeeded(&mcp.finish());
}

#[test]
fn mcp_stdio複数processはcallごとの再読込で互いのwriteを保持する() {
    let storage = TestStorageDirectory::new();
    let mut mcp_a = McpSession::spawn(storage.path());
    let mut mcp_b = McpSession::spawn(storage.path());
    mcp_a.initialize("freshness-a");
    mcp_b.initialize("freshness-b");

    let created_a = mcp_a.call_tool("create-a", "create_task", json!({"name": "created by A"}));
    assert_eq!(created_a["result"]["isError"], false);
    let created_b = mcp_b.call_tool("create-b", "create_task", json!({"name": "created by B"}));
    assert_eq!(created_b["result"]["isError"], false);

    let listed = mcp_a.call_tool("list-after-b", "list_tasks", json!({}));
    let names = listed["result"]["structuredContent"]["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"created by A"));
    assert!(names.contains(&"created by B"));

    assert_process_succeeded(&mcp_a.finish());
    assert_process_succeeded(&mcp_b.finish());
}

#[test]
fn mcp_stdio_list_tasksはcursorを継続しrepository更新後は失効させる() {
    let storage = TestStorageDirectory::new();
    seed_projects(storage.path(), 103);
    let mut reader = McpSession::spawn(storage.path());
    reader.initialize("pagination-reader");

    let first = reader.call_tool("first-page", "list_tasks", json!({}));
    let first_content = &first["result"]["structuredContent"];
    assert_eq!(first_content["tasks"].as_array().unwrap().len(), 100);
    assert!(first_content.to_string().len() <= 128 * 1024);
    let cursor = first_content["next_cursor"].as_str().unwrap().to_string();

    let second = reader.call_tool(
        "second-page",
        "list_tasks",
        json!({"limit": 5, "cursor": cursor}),
    );
    assert_eq!(
        second["result"]["structuredContent"]["tasks"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        second["result"]["structuredContent"]["next_cursor"],
        Value::Null
    );

    let before_mutation = reader.call_tool("before-mutation", "list_tasks", json!({"limit": 1}));
    let stale_cursor = before_mutation["result"]["structuredContent"]["next_cursor"]
        .as_str()
        .unwrap()
        .to_string();
    let mut writer = McpSession::spawn(storage.path());
    writer.initialize("pagination-writer");
    let created = writer.call_tool(
        "mutate-repository",
        "create_task",
        json!({"name": "revision change"}),
    );
    assert_eq!(created["result"]["isError"], false);
    assert_process_succeeded(&writer.finish());

    let stale = reader.call_tool(
        "stale-cursor",
        "list_tasks",
        json!({"limit": 1, "cursor": stale_cursor}),
    );
    let error = &stale["result"]["structuredContent"]["error"];
    assert_eq!(error["code"], "invalid_input");
    assert_eq!(error["field"], "cursor");
    assert!(error["message"].as_str().unwrap().contains("revision"));
    assert_process_succeeded(&reader.finish());
}

#[test]
fn mcp_stdio_task不明と入力不正と未完了childのerror_codeを区別する() {
    let storage = TestStorageDirectory::new();
    let missing_id = Uuid::new_v4().to_string();
    let missing = call_tool(
        storage.path(),
        "missing",
        "get_task",
        Some(json!({"task_id": missing_id})),
    );
    assert_eq!(
        missing["result"]["structuredContent"]["error"]["code"],
        "task_not_found"
    );

    let invalid_name = call_tool(
        storage.path(),
        "invalid-name",
        "create_task",
        Some(json!({"name": ""})),
    );
    assert_eq!(invalid_name["error"]["code"], -32602);
    assert_eq!(invalid_name["error"]["data"]["field"], "name");
    let invalid_number = call_tool(
        storage.path(),
        "invalid-number",
        "create_task",
        Some(json!({"name": "invalid estimate", "estimated_work_seconds": -1})),
    );
    assert_eq!(invalid_number["error"]["code"], -32602);
    assert_eq!(
        invalid_number["error"]["data"]["field"],
        "estimated_work_seconds"
    );
    let invalid_datetime = call_tool(
        storage.path(),
        "invalid-datetime",
        "defer_task",
        Some(json!({"task_id": missing_id, "pending_until": "invalid"})),
    );
    assert_eq!(
        invalid_datetime["result"]["structuredContent"]["error"]["code"],
        "invalid_input"
    );
    assert_eq!(
        invalid_datetime["result"]["structuredContent"]["error"]["field"],
        "pending_until"
    );

    let created = call_tool(
        storage.path(),
        "create-parent-with-child",
        "create_task",
        Some(json!({"name": "parent with child"})),
    );
    let parent_id = created["result"]["structuredContent"]["task_id"]
        .as_str()
        .unwrap();
    let breakdown = call_tool(
        storage.path(),
        "add-undone-child",
        "breakdown_task",
        Some(json!({"parent_id": parent_id, "names": ["undone child"]})),
    );
    assert_eq!(breakdown["result"]["isError"], false);
    let rejected = call_tool(
        storage.path(),
        "reject-parent-completion",
        "complete_task",
        Some(json!({"task_id": parent_id})),
    );
    assert_eq!(rejected["result"]["isError"], true);
    assert_eq!(
        rejected["result"]["structuredContent"]["error"]["code"],
        "has_undone_children"
    );
}

#[cfg(unix)]
#[test]
fn mcp_stdio_filesystemへのsave失敗後は後続tool_callを拒否する() {
    use std::os::unix::fs::PermissionsExt;

    let storage = TestStorageDirectory::new();
    let mut mcp = McpSession::spawn(storage.path());
    mcp.initialize("save-failure");
    let lock_file_initializer = StorageLock::acquire(storage.path(), LockMode::Cli).unwrap();
    drop(lock_file_initializer);
    let original_mode = fs::metadata(storage.path()).unwrap().permissions().mode();
    let permission_guard = PermissionRestoreGuard::set_mode(storage.path(), 0o500);
    let probe_path = storage.path().join("permission-probe");
    match fs::write(&probe_path, b"probe") {
        Err(error) => assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied),
        Ok(()) => {
            let _ = fs::remove_file(probe_path);
            panic!("test requires directory write permission to be denied");
        }
    }
    let save_failed = mcp.call_tool(
        "save-failure",
        "create_task",
        json!({"name": "cannot save"}),
    );
    drop(permission_guard);
    assert_eq!(
        fs::metadata(storage.path()).unwrap().permissions().mode(),
        original_mode
    );

    assert_eq!(save_failed["id"], "save-failure");
    assert_eq!(save_failed["result"]["isError"], true);
    assert_eq!(
        save_failed["result"]["structuredContent"]["error"]["code"],
        "repository_save_failed"
    );

    let cli_lock = StorageLock::acquire(storage.path(), LockMode::Cli).unwrap();
    let poisoned = mcp.call_tool("read-after-save-failure", "list_tasks", json!({}));
    assert_structured_tool_error(
        &poisoned,
        "read-after-save-failure",
        "repository_state_uncertain",
        "restart_server",
    );
    drop(cli_lock);

    assert_process_succeeded(&mcp.finish());
}

fn call_tool(storage_directory: &Path, id: &str, name: &str, arguments: Option<Value>) -> Value {
    call_tool_in_process(spawn_mcp(storage_directory), id, name, arguments)
}

fn call_tool_with_config(
    storage: &TestStorageDirectory,
    id: &str,
    name: &str,
    arguments: Value,
) -> Value {
    let child = mcp_command(storage.path())
        .env("SCHRONU_CONFIG_PATH", &storage.config_path)
        .spawn()
        .unwrap();
    call_tool_in_process(child, id, name, Some(arguments))
}

fn call_tool_in_process(mut child: Child, id: &str, name: &str, arguments: Option<Value>) -> Value {
    let mut tool_params = json!({"name": name});
    if let Some(arguments) = arguments {
        tool_params["arguments"] = arguments;
    }
    let requests = [
        json!({
            "jsonrpc": "2.0",
            "id": format!("initialize-{id}"),
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "integration-test", "version": "1.0"}
            }
        }),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": tool_params
        }),
    ];
    {
        let stdin = child.stdin.as_mut().unwrap();
        for request in requests {
            writeln!(stdin, "{request}").unwrap();
        }
    }
    drop(child.stdin.take());
    let output = wait_with_output(child);
    assert_process_succeeded(&output);
    let responses = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[1]["id"], id);
    responses.into_iter().nth(1).unwrap()
}

struct McpSession {
    child: Option<Child>,
    responses: mpsc::Receiver<Result<String, std::io::Error>>,
    stdout_log: Arc<Mutex<Vec<String>>>,
    stdout_reader: Option<JoinHandle<()>>,
    stderr_log: Arc<Mutex<Vec<String>>>,
    stderr_reader: Option<JoinHandle<()>>,
}

impl McpSession {
    fn spawn(storage_directory: &Path) -> Self {
        Self::from_child(spawn_mcp(storage_directory))
    }

    fn from_child(mut child: Child) -> Self {
        let stdout = child.stdout.take().unwrap();
        let (sender, responses) = mpsc::channel();
        let stdout_log = Arc::new(Mutex::new(Vec::new()));
        let stdout_log_for_reader = Arc::clone(&stdout_log);
        let stdout_reader = thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if let Ok(line) = &line {
                    stdout_log_for_reader.lock().unwrap().push(line.clone());
                }
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let stderr = child.stderr.take().unwrap();
        let stderr_log = Arc::new(Mutex::new(Vec::new()));
        let stderr_log_for_reader = Arc::clone(&stderr_log);
        let stderr_reader = thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                match line {
                    Ok(line) => stderr_log_for_reader.lock().unwrap().push(line),
                    Err(error) => {
                        stderr_log_for_reader
                            .lock()
                            .unwrap()
                            .push(format!("stderr read failed: {error}"));
                        break;
                    }
                }
            }
        });
        Self {
            child: Some(child),
            responses,
            stdout_log,
            stdout_reader: Some(stdout_reader),
            stderr_log,
            stderr_reader: Some(stderr_reader),
        }
    }

    fn initialize(&mut self, id_suffix: &str) {
        self.send(json!({
            "jsonrpc": "2.0",
            "id": format!("initialize-{id_suffix}"),
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "integration-test", "version": "1.0"}
            }
        }));
        let response = self.read_response();
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], format!("initialize-{id_suffix}"));
        assert_eq!(response["result"]["protocolVersion"], "2025-06-18");
        self.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        self.send(json!({
            "jsonrpc": "2.0",
            "id": format!("tools-list-after-initialize-{id_suffix}"),
            "method": "tools/list"
        }));
        let tools_list = self.read_response();
        assert_eq!(tools_list["jsonrpc"], "2.0");
        assert_eq!(
            tools_list["id"],
            format!("tools-list-after-initialize-{id_suffix}")
        );
        assert!(tools_list["result"]["tools"].is_array());
    }

    fn call_tool(&mut self, id: &str, name: &str, arguments: Value) -> Value {
        self.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments}
        }));
        self.read_response()
    }

    fn send(&mut self, request: Value) {
        let result = writeln!(
            self.child.as_mut().unwrap().stdin.as_mut().unwrap(),
            "{request}"
        );
        if let Err(error) = result {
            self.response_failure(&format!("stdin write failed: {error}"));
        }
    }

    fn read_response(&self) -> Value {
        let line = match self.responses.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(line)) => line,
            Ok(Err(error)) => self.response_failure(&format!("stdout read failed: {error}")),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.response_failure("did not return a response within 5 seconds")
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.response_failure("exited before returning a response")
            }
        };
        serde_json::from_str(&line).unwrap()
    }

    fn response_failure(&self, reason: &str) -> ! {
        panic!(
            "schronu-mcp {reason}\nstdout so far:\n{}\nstderr so far:\n{}",
            self.stdout_log.lock().unwrap().join("\n"),
            self.stderr_log.lock().unwrap().join("\n")
        )
    }

    fn finish(mut self) -> Output {
        drop(self.child.as_mut().unwrap().stdin.take());
        let (status, timed_out) = wait_for_child(self.child.as_mut().unwrap());
        self.stdout_reader.take().unwrap().join().unwrap();
        self.stderr_reader.take().unwrap().join().unwrap();
        let output = Output {
            status,
            stdout: self.stdout_log.lock().unwrap().join("\n").into_bytes(),
            stderr: self.stderr_log.lock().unwrap().join("\n").into_bytes(),
        };
        self.child.take();
        if timed_out {
            panic!(
                "schronu-mcp timed out\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        output
    }
}

impl Drop for McpSession {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        drop(child.stdin.take());
        if child.try_wait().ok().flatten().is_none() {
            let _ = child.kill();
        }
        let _ = child.wait();
        if let Some(stdout_reader) = self.stdout_reader.take() {
            let _ = stdout_reader.join();
        }
        if let Some(stderr_reader) = self.stderr_reader.take() {
            let _ = stderr_reader.join();
        }
    }
}

fn assert_structured_tool_error(
    response: &Value,
    expected_id: &str,
    expected_code: &str,
    expected_recovery: &str,
) {
    assert_eq!(response["jsonrpc"], "2.0");
    assert_eq!(response["id"], expected_id);
    assert_eq!(response["result"]["isError"], true);
    let structured = &response["result"]["structuredContent"];
    let content = response["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(serde_json::from_str::<Value>(content).unwrap(), *structured);
    let error = &structured["error"];
    assert_eq!(error["code"], expected_code);
    assert_eq!(error["recovery"], expected_recovery);
    assert!(error["message"]
        .as_str()
        .is_some_and(|message| !message.is_empty()));
}

fn spawn_mcp(storage_directory: &Path) -> Child {
    mcp_command(storage_directory).spawn().unwrap()
}

fn mcp_command(storage_directory: &Path) -> Command {
    let executable = env!("CARGO_BIN_EXE_schronu-mcp");
    let mut command = Command::new(executable);
    command
        .env("SCHRONU_STORAGE_DIR", storage_directory)
        .env_remove("SCHRONU_CONFIG_PATH")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn assert_process_succeeded(output: &Output) {
    assert!(
        output.status.success(),
        "schronu-mcp exited with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn wait_with_output(child: Child) -> Output {
    let mut child = child;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let output = child.wait_with_output().unwrap();
            panic!(
                "schronu-mcp timed out\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_child(child: &mut Child) -> (std::process::ExitStatus, bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return (status, false);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return (child.wait().unwrap(), true);
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn fill_leewayは親の保留変更を再承認し親子をまとめて永続化する() {
    let storage = TestStorageDirectory::new();
    let now = Local::now().with_nanosecond(0).unwrap();
    let target = now.date_naive() + Days::new(2);
    let source = target + Days::new(1);
    let start = local_time(target, 6, 0);
    let parent = TaskHandle::with_identity("後続作業", Uuid::new_v4(), now).unwrap();
    parent.set_start_time(start).unwrap();
    parent.set_estimated_work_seconds(4 * 3600).unwrap();
    let child_id = Uuid::new_v4();
    let mut child = TaskAttr::with_identity("先行作業", child_id, now);
    child.set_start_time(start);
    child.set_estimated_work_seconds(1800);
    child.set_pending_until(local_time(source, 6, 0));
    child.set_orig_status(Status::Pending);
    parent.create_child(child).unwrap();
    let anchor = TaskHandle::with_identity("対象日作業", Uuid::new_v4(), now).unwrap();
    anchor.set_start_time(start).unwrap();
    anchor.set_estimated_work_seconds(10 * 3600).unwrap();
    let mut repo = TaskRepository::new(storage.path().to_str().unwrap());
    repo.sync_clock(now).unwrap();
    repo.load().unwrap();
    repo.start_new_project(parent.clone()).unwrap();
    repo.start_new_project(anchor).unwrap();
    repo.save().unwrap();
    let before = persistent_storage_bytes(storage.path());
    let call =
        |args| call_tool_with_config(&storage, "fill", "fill_leeway", args)["result"].clone();
    let preview = || call(json!({"dist_date":target}))["structuredContent"].clone();
    let apply = |plan: &Value| call(json!({"dist_date":target,"approved_plan":plan["plan_id"]}));
    let first = preview();
    assert_eq!(
        first["moves"][0]["parent_deferral"]["task_id"],
        json!(parent.get_id().unwrap()),
        "{first}"
    );
    assert_eq!(first["moves"][0]["task_id"], json!(child_id));
    assert_eq!(
        first["moves"][0]["parent_deferral"]["pending_until"],
        json!(local_time(source, 6, 0))
    );
    storage.write_busy_time_slots(|day| if day==source.weekday() {
        "\n      - start_time: '06:00'\n        duration_minutes: 30\n        name: recurring slot\n"
    }else{" []\n"});
    let second = preview();
    assert_eq!(
        second["moves"][0]["parent_deferral"]["pending_until"],
        json!(local_time(source, 6, 30))
    );
    assert_ne!(first["plan_id"], second["plan_id"]);
    assert_eq!(apply(&first)["isError"], true);
    assert_eq!(persistent_storage_bytes(storage.path()), before);
    assert_eq!(apply(&second)["structuredContent"]["applied"], true);
    let mut reloaded = TaskRepository::new(storage.path().to_str().unwrap());
    reloaded.sync_clock(now).unwrap();
    reloaded.load().unwrap();
    let saved_parent = reloaded
        .get_by_id(parent.get_id().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(saved_parent.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        saved_parent.get_pending_until().unwrap(),
        local_time(source, 6, 30)
    );
    let saved_child = reloaded.get_by_id(child_id).unwrap().unwrap();
    assert_eq!(
        saved_child.get_pending_until().unwrap().date_naive(),
        target
    );
    assert_eq!(preview()["before_seconds"], second["after_seconds"]);
}

#[test]
fn fill_leewayは一度保留した親を翌日に前倒しし最終案だけを保存する() {
    let storage = TestStorageDirectory::new();
    let now = Local::now().with_nanosecond(0).unwrap();
    let first = now.date_naive() + Days::new(2);
    let next = first + Days::new(1);
    let source = next + Days::new(2);
    let mut repo = TaskRepository::new(storage.path().to_str().unwrap());
    repo.sync_clock(now).unwrap();
    repo.load().unwrap();
    for (date, hours) in [(first, 10), (next, 2)] {
        let anchor = TaskHandle::with_identity("既存作業", Uuid::new_v4(), now).unwrap();
        anchor.set_start_time(local_time(date, 6, 0)).unwrap();
        anchor.set_estimated_work_seconds(hours * 3600).unwrap();
        repo.start_new_project(anchor).unwrap();
    }
    let parent_id = Uuid::new_v4();
    let parent = TaskHandle::with_identity("親作業", parent_id, now).unwrap();
    parent.set_start_time(local_time(first, 6, 0)).unwrap();
    parent.set_estimated_work_seconds(4 * 3600).unwrap();
    let child_id = Uuid::new_v4();
    let mut child = TaskAttr::with_identity("子作業", child_id, now);
    child.set_start_time(local_time(first, 6, 0));
    child.set_estimated_work_seconds(1800);
    child.set_pending_until(local_time(source, 6, 0));
    child.set_orig_status(Status::Pending);
    parent.create_child(child).unwrap();
    repo.start_new_project(parent).unwrap();
    repo.save().unwrap();
    let call = |args| {
        call_tool_with_config(&storage, "fill", "fill_leeway", args)["result"]["structuredContent"]
            .clone()
    };
    let initial = call(json!({"dist_date":first}));
    assert_eq!(
        initial["moves"][0]["parent_deferral"]["task_id"],
        json!(parent_id)
    );
    let plan = call(json!({"dist_date":next}));
    assert_eq!(plan["moves"].as_array().unwrap().len(), 2, "{plan}");
    assert!(plan["moves"][0].get("parent_deferral").is_none());
    for (i, (id, date)) in [(child_id, first), (parent_id, next)]
        .into_iter()
        .enumerate()
    {
        assert_eq!(plan["moves"][i]["task_id"], json!(id));
        assert_eq!(plan["moves"][i]["dist_date"], json!(date));
    }
    let applied = call(json!({"dist_date":next,"approved_plan":plan["plan_id"]}));
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["moves"], plan["moves"]);
    repo.load().unwrap();
    for (id, date) in [(child_id, first), (parent_id, next)] {
        let task = repo.get_by_id(id).unwrap().unwrap();
        assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
        assert_eq!(task.get_pending_until().unwrap().date_naive(), date);
    }
    assert_eq!(
        call(json!({"dist_date":next}))["before_seconds"],
        plan["after_seconds"]
    );
}

#[test]
fn 詰とfill_leewayは同一条件で移動と親保留と余差累が一致する() {
    assert_pack_parity(false);
}

#[test]
fn 詰とfill_leewayは非既定設定と異なるcwdでも余差累が一致する() {
    assert_pack_parity(true);
}

fn assert_pack_parity(nondefault_config: bool) {
    let cli = TestStorageDirectory::new();
    let mcp = TestStorageDirectory::new();
    let now = Local::now().with_nanosecond(0).unwrap();
    let date = now.date_naive() + Days::new(2);
    let source = date + Days::new(3);
    let start = local_time(date, 6, 0);
    let parent_id = Uuid::new_v4();
    let child_id = Uuid::new_v4();
    let anchor_id = Uuid::new_v4();
    for storage in [&cli, &mcp] {
        if nondefault_config {
            fs::write(
            &storage.config_path,
            "busy_time_slots_yaml_path: busy_time_slots.yaml\nend_of_day_offset_minutes: -120\n",
        )
        .unwrap();
            storage.write_busy_time_slots(|_| "\n      - start_time: '06:00'\n        duration_minutes: 180\n        name: recurring slot\n");
        }
        let mut repo = TaskRepository::new(storage.path().to_str().unwrap());
        repo.sync_clock(now).unwrap();
        repo.load().unwrap();
        let parent = TaskHandle::with_identity("後続作業", parent_id, now).unwrap();
        parent.set_start_time(start).unwrap();
        parent.set_estimated_work_seconds(4 * 3600).unwrap();
        let mut child = TaskAttr::with_identity("先行作業", child_id, now);
        child.set_start_time(start);
        child.set_estimated_work_seconds(1800);
        child.set_pending_until(local_time(source, 6, 0));
        child.set_orig_status(Status::Pending);
        parent.create_child(child).unwrap();
        let anchor = TaskHandle::with_identity("対象日作業", anchor_id, now).unwrap();
        anchor.set_start_time(start).unwrap();
        anchor
            .set_estimated_work_seconds(if nondefault_config {
                7 * 3600
            } else {
                10 * 3600
            })
            .unwrap();
        repo.start_new_project(parent).unwrap();
        repo.start_new_project(anchor).unwrap();
        repo.save().unwrap();
    }
    let call = |storage: &TestStorageDirectory, args| {
        let child = mcp_command(storage.path())
            .current_dir(&storage.root)
            .env("SCHRONU_CONFIG_PATH", &storage.config_path)
            .spawn()
            .unwrap();
        let response = call_tool_in_process(child, "fill", "fill_leeway", Some(args));
        assert_eq!(response["result"]["isError"], false, "{response}");
        response["result"]["structuredContent"].clone()
    };
    let plan = call(&mcp, json!({"dist_date":date}));
    assert_eq!(plan["moves"][0]["task_id"], json!(child_id));
    assert_eq!(
        plan["moves"][0]["parent_deferral"]["task_id"],
        json!(parent_id)
    );
    let original = persistent_storage_bytes(cli.path());
    for alias in ["詰", "pack"] {
        let output = cli
            .cli_command()
            .current_dir(&cli.path)
            .args([alias, &date.to_string(), "preview"])
            .output()
            .unwrap();
        assert_process_succeeded(&output);
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            text.contains(&format!("詰\t{source}\t{date}\t00:30")),
            "{text}"
        );
        let parent_time = if nondefault_config { "09:00" } else { "06:00" };
        assert!(
            text.contains(&format!("親保留\t{source} {parent_time}\t{parent_id}")),
            "{text}"
        );
        assert!(text.contains(&child_id.to_string()));
        assert!(text.contains("保存していません"));
        let signed_time = |value: Option<&Value>| {
            value.map_or_else(
                || "予定なし".to_string(),
                |value| {
                    let seconds = value.as_i64().unwrap();
                    let minutes = seconds.unsigned_abs() / 60;
                    format!(
                        "{}{:02}:{:02}",
                        if seconds >= 0 { '+' } else { '-' },
                        minutes / 60,
                        minutes % 60
                    )
                },
            )
        };
        let before = plan["before_seconds"].as_object().unwrap();
        let after = plan["after_seconds"].as_object().unwrap();
        let dates = before
            .keys()
            .chain(after.keys())
            .collect::<std::collections::BTreeSet<_>>();
        // CLIの試算表示は移動先の最終日までです。移動元を含む全日付は反映後にも照合します。
        for day in dates
            .into_iter()
            .filter(|day| day.as_str() <= date.to_string().as_str())
        {
            let expected = format!(
                "{day}\t{} → {}",
                signed_time(before.get(day)),
                signed_time(after.get(day))
            );
            assert!(text.contains(&expected), "missing {expected}: {text}");
        }
        assert_eq!(persistent_storage_bytes(cli.path()), original);
    }
    let output = cli
        .cli_command()
        .args(["詰", &date.to_string()])
        .output()
        .unwrap();
    assert_process_succeeded(&output);
    assert_eq!(
        call(
            &mcp,
            json!({"dist_date":date,"approved_plan":plan["plan_id"]})
        )["applied"],
        true
    );
    for id in [parent_id, child_id] {
        let read = |storage| {
            call_tool_with_config(storage, "task", "get_task", json!({"task_id":id}))["result"]
                ["structuredContent"]["task"]
                .clone()
        };
        assert_eq!(read(&cli), read(&mcp));
    }
    for storage in [&cli, &mcp] {
        assert_eq!(
            call(storage, json!({"dist_date":date}))["before_seconds"],
            plan["after_seconds"]
        );
    }
}

#[path = "mcp_stdio/configuration.rs"]
mod configuration;
