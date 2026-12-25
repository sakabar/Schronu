#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const STANDARD_MACOS_PATH: &str = "/usr/bin:/bin";
static TEMPORARY_DIRECTORY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TemporaryDirectory(PathBuf);

impl TemporaryDirectory {
    fn new() -> Self {
        let sequence = TEMPORARY_DIRECTORY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "schronu-copy-for-spreadsheet-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("temporary command directory is created");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn repository_path(path: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn run_copy_script(path: &str, input: &str) -> Output {
    let mut command = Command::new("/bin/zsh");
    command
        .arg(repository_path("shell/copy_for_spreadsheet.sh"))
        .env("PATH", path)
        .env_remove("SCHRONU_CONFIG_PATH")
        .env_remove("SCHRONU_BIN");
    run_copy_command(command, input)
}

fn run_copy_command(mut command: Command, input: &str) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("copy_for_spreadsheet.sh starts");
    child
        .stdin
        .take()
        .expect("script stdin")
        .write_all(input.as_bytes())
        .expect("fixture is written to script stdin");
    child.wait_with_output().expect("script exits")
}

fn configured_copy_command(config: &Path) -> Command {
    let mut command = Command::new("/bin/zsh");
    command
        .arg(repository_path("shell/copy_for_spreadsheet.sh"))
        .env("PATH", STANDARD_MACOS_PATH)
        .env("SCHRONU_CONFIG_PATH", config)
        .env("SCHRONU_BIN", env!("CARGO_BIN_EXE_schronu"));
    command
}

#[test]
fn copy_for_spreadsheetは設定した開始境界で睡眠行を判定する() {
    let directory = TemporaryDirectory::new();
    let config = directory.path().join("config.yaml");
    fs::write(
        &config,
        "start_of_day_time: '01:00'\nend_of_day_offset_minutes: -360\n",
    )
    .unwrap();
    let input = "0001 22222222-2222-2222-2222-222222222222 - ____-00:00 01/02(水)-01:00~01:30 0 30 01 維 boundary task\n\
0000 11111111-1111-1111-1111-111111111111 - ____-00:00 01/02(水)-00:30~01:00 0 30 01 維 earlier task\n";
    let output = run_copy_command(configured_copy_command(&config), input);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let rows: Vec<_> = stdout
        .lines()
        .take(2)
        .map(|row| row.split('\t').collect::<Vec<_>>())
        .collect();
    assert_eq!(rows[0][13], "");
    assert_eq!(rows[1][13], "F");
    assert!(rows[1][15].contains("+420"));
    assert_eq!(rows[1][6], "30");
}

#[test]
fn copy_for_spreadsheetは設定読込失敗時に出力を公開しない() {
    let directory = TemporaryDirectory::new();
    let config = directory.path().join("invalid.yaml");
    fs::write(&config, "start_of_day_time: '25:00'\n").unwrap();
    assert_failure_without_output(run_copy_command(configured_copy_command(&config), ""));
}

#[test]
fn copy_for_spreadsheetは空の設定pathを既定値へ戻さない() {
    assert_failure_without_output(run_copy_command(configured_copy_command(Path::new("")), ""));
}

fn assert_failure_without_output(output: Output) {
    assert!(
        !output.status.success(),
        "script unexpectedly succeeded with stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        output.stdout.is_empty(),
        "failed conversion must not publish task rows or padding: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn copy_for_spreadsheetはmacos標準pathでtask行とpaddingを生成する() {
    let fixture_directory = repository_path("tests/fixtures/copy_for_spreadsheet_portability");
    let input = fs::read_to_string(fixture_directory.join("cli-output.txt"))
        .expect("CLI output fixture exists");
    let expected_task_rows = fs::read_to_string(fixture_directory.join("task-rows.tsv"))
        .expect("task rows fixture exists");

    let output = run_copy_script(STANDARD_MACOS_PATH, &input);
    assert!(
        output.status.success(),
        "script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).expect("script output is UTF-8");
    let lines: Vec<_> = stdout.lines().collect();
    let expected_task_lines: Vec<_> = expected_task_rows.lines().collect();
    for (actual, expected) in lines.iter().zip(&expected_task_lines) {
        assert_eq!(actual.strip_suffix('\t'), Some(*expected));
        assert_eq!(actual.split('\t').count(), 18);
    }
    assert_eq!(lines.len(), expected_task_lines.len() + 50);
    assert!(
        lines[expected_task_lines.len()..]
            .iter()
            .all(|line| *line == "\t\t\t\t\t\t\t\t\t\t"),
        "all padding rows have ten empty columns"
    );
}

#[test]
fn copy_for_spreadsheetは前段command失敗時に出力を公開しない() {
    let command_directory = TemporaryDirectory::new();
    let fake_awk = command_directory.path().join("awk");
    fs::write(
        &fake_awk,
        "#!/bin/sh\nprintf '%s\\n' '0000\t22222222-2222-2222-2222-222222222222\t!\t____-00:00\t06/21(土)-18:00~18:40\t0\t40\t01\t維\t日本語 task'\nexit 71\n",
    )
    .expect("fake awk is written");
    let mut permissions = fs::metadata(&fake_awk)
        .expect("fake awk metadata exists")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&fake_awk, permissions).expect("fake awk is executable");

    let path = format!(
        "{}:{STANDARD_MACOS_PATH}",
        command_directory.path().display()
    );
    assert_failure_without_output(run_copy_script(&path, "ignored input\n"));
}

#[test]
fn copy_for_spreadsheetは必須command欠落時に出力を公開しない() {
    let empty_path = TemporaryDirectory::new();
    assert_failure_without_output(run_copy_script(
        empty_path.path().to_str().expect("temporary path is UTF-8"),
        "ignored input\n",
    ));
}
