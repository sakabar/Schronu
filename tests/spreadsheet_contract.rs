#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug)]
struct SpreadsheetColumn {
    letter: String,
    index: usize,
    name: String,
    sync: bool,
    time_format: Option<String>,
    purpose: String,
}

fn repository_path(path: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn parse_columns() -> Vec<SpreadsheetColumn> {
    fs::read_to_string(repository_path("spreadsheet_columns.tsv"))
        .expect("spreadsheet column manifest exists")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            assert_eq!(fields.len(), 7, "manifest row has seven fields: {line}");
            SpreadsheetColumn {
                letter: fields[0].to_owned(),
                index: fields[1].parse().expect("column index is numeric"),
                name: fields[2].to_owned(),
                sync: fields[4].parse().expect("sync flag is boolean"),
                time_format: (!fields[5].is_empty()).then(|| fields[5].to_owned()),
                purpose: fields[6].to_owned(),
            }
        })
        .collect()
}

fn column<'a>(columns: &'a [SpreadsheetColumn], name: &str) -> &'a SpreadsheetColumn {
    columns
        .iter()
        .find(|column| column.name == name)
        .unwrap_or_else(|| panic!("manifest column exists: {name}"))
}

fn time_format_ranges(columns: &[SpreadsheetColumn]) -> Vec<String> {
    let mut time_columns: Vec<_> = columns
        .iter()
        .filter(|column| column.time_format.as_deref() == Some("hh:mm"))
        .collect();
    time_columns.sort_by_key(|column| column.index);
    let mut ranges = Vec::new();
    let mut start = time_columns[0];
    let mut end = time_columns[0];
    for column in time_columns.into_iter().skip(1) {
        if column.index == end.index + 1 {
            end = column;
            continue;
        }
        ranges.push(format!("'{}3:{}500'", start.letter, end.letter));
        start = column;
        end = column;
    }
    ranges.push(format!("'{}3:{}500'", start.letter, end.letter));
    ranges
}

fn run_script(path: &str, arguments: &[&str], input: &str) -> String {
    let mut child = Command::new("zsh")
        .arg(repository_path(path))
        .args(arguments)
        .env_remove("SCHRONU_CONFIG_PATH")
        .env_remove("SCHRONU_BIN")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spreadsheet script starts");
    child
        .stdin
        .take()
        .expect("script stdin")
        .write_all(input.as_bytes())
        .expect("fixture is written to script stdin");
    let output = child.wait_with_output().expect("spreadsheet script exits");
    assert!(
        output.status.success(),
        "script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("script output is UTF-8")
}

#[test]
fn spreadsheet_column_manifestはaからs列の既存契約を定義する() {
    let columns = parse_columns();
    assert_eq!(columns.len(), 19);
    for (name, index) in [
        ("ind", 1),
        ("deadline", 4),
        ("estimated_datetime", 5),
        ("rank", 6),
        ("priority", 8),
    ] {
        assert_eq!(column(&columns, name).index, index);
    }
    assert_eq!(column(&columns, "task_id").index, 2);
    assert_eq!(column(&columns, "task_name").index, 10);
    assert_eq!(column(&columns, "start_time").index, 12);
    assert_eq!(column(&columns, "finish_flag").index, 14);
    assert_eq!(column(&columns, "finish_time").index, 16);
    assert_eq!(column(&columns, "should_extract").index, 17);
    assert_eq!(column(&columns, "defer_command").index, 18);
    assert_eq!(column(&columns, "actual_work_time").index, 19);
    assert_eq!(
        columns
            .iter()
            .filter(|column| column.sync)
            .map(|column| column.index)
            .collect::<Vec<_>>(),
        [12, 14, 16, 18]
    );
    assert_eq!(time_format_ranges(&columns), ["'L3:M500'", "'O3:P500'"]);
    assert!(column(&columns, "ind").purpose.contains("B列task_id"));
    assert!(column(&columns, "task_id").purpose.contains("A列ind"));
    for name in ["start_time", "finish_time"] {
        assert!(column(&columns, name).purpose.contains("対応segment"));
    }
    for name in ["finish_flag", "defer_command"] {
        assert!(column(&columns, name)
            .purpose
            .contains("同一task_idの全segment"));
    }
}

#[test]
fn cli出力からspreadsheetを経由してコマンド生成まで列契約を維持する() {
    let cli_output =
        fs::read_to_string(repository_path("tests/fixtures/spreadsheet/cli-output.txt"))
            .expect("CLI output fixture exists");
    let copied = run_script("shell/copy_for_spreadsheet.sh", &[], &cli_output);
    let copied_rows: Vec<_> = copied
        .lines()
        .filter(|line| line.chars().any(|character| character != '\t'))
        .collect();
    let expected_copied = fs::read_to_string(repository_path(
        "tests/fixtures/spreadsheet/copied-rows.tsv",
    ))
    .expect("copied rows fixture exists");
    let expected_copied_rows: Vec<_> = expected_copied.lines().collect();
    assert_eq!(copied_rows.len(), expected_copied_rows.len());
    for (actual, expected) in copied_rows.iter().zip(&expected_copied_rows) {
        assert_eq!(actual.strip_suffix('\t'), Some(*expected));
        assert_eq!(actual.split('\t').count(), 18);
    }

    let spreadsheet = fs::read_to_string(repository_path(
        "tests/fixtures/spreadsheet/sheet-values.tsv",
    ))
    .expect("spreadsheet values fixture exists");
    let copied_task_names: Vec<_> = copied_rows
        .iter()
        .map(|row| {
            let fields: Vec<_> = row.split('\t').collect();
            (fields[1], fields[9])
        })
        .collect();
    for row in spreadsheet.lines().filter(|line| !line.is_empty()) {
        let fields: Vec<_> = row.split('\t').collect();
        if fields[1].is_empty() {
            continue;
        }
        assert!(
            copied_task_names
                .iter()
                .any(|(task_id, task_name)| *task_id == fields[1] && *task_name == fields[9]),
            "spreadsheet fixture must retain copied B/J values: {row}"
        );
    }

    let commands = run_script(
        "shell/generate_command_from_spreadsheet.sh",
        &["--stdin"],
        &spreadsheet,
    );
    let expected_commands = fs::read_to_string(repository_path(
        "tests/fixtures/spreadsheet/generated-commands.txt",
    ))
    .expect("generated commands fixture exists");
    assert_eq!(commands, format!("{expected_commands}\n"));
}

#[test]
fn copy_for_spreadsheetは同一taskの異なるsegment_identityを保持する() {
    let task_id = "22222222-2222-2222-2222-222222222222";
    let cli_output = format!(
        "0001 {task_id} - ____-00:40 06/21(土)-18:40~19:20 0 40 01 維 分割task\n\
         0000 {task_id} - ____-00:00 06/21(土)-18:00~18:40 0 40 01 維 分割task\n"
    );

    let copied = run_script("shell/copy_for_spreadsheet.sh", &[], &cli_output);
    let identities = copied
        .lines()
        .filter(|line| !line.is_empty())
        .take(2)
        .map(|line| line.split('\t').take(2).collect::<Vec<_>>())
        .collect::<Vec<_>>();

    assert_eq!(
        identities,
        [vec!["0000", task_id], vec!["0001", task_id]],
        "A列indとB列task_idをcopy後も組として保持する"
    );
}

#[test]
fn copy_for_spreadsheetは日付境界と空き日行を無視する() {
    let cli_output = format!(
        "0001 22222222-2222-2222-2222-222222222222 - ____-00:30 06/22(日)-10:00~10:30 0 30 01 維 翌日task\n{}\n\
         {}2日間の空き時間{}\n\
         0000 11111111-1111-1111-1111-111111111111 - ____-00:30 06/21(土)-10:00~10:30 0 30 01 維 今日task\n",
        "-".repeat(88),
        "-".repeat(88),
        "-".repeat(54)
    );

    let copied = run_script("shell/copy_for_spreadsheet.sh", &[], &cli_output);
    let task_rows = copied
        .lines()
        .filter(|line| line.chars().any(|character| character != '\t'))
        .collect::<Vec<_>>();

    assert_eq!(task_rows.len(), 2);
    assert_eq!(task_rows[0].split('\t').nth(9), Some("今日task"));
    assert_eq!(task_rows[1].split('\t').nth(9), Some("翌日task"));
}

#[test]
fn copy_for_spreadsheetはprojected予定行を無視する() {
    let cli_output = "0001 00000000-0000-0000-0000-000000000000 ! ____-00:00 06/24(火)-06:00~07:00 0 60 07 回 3日ごとの筋トレ\n\
0000 22222222-2222-2222-2222-222222222222 - ____-00:30 06/21(土)-10:00~10:30 0 30 01 維 実体task\n";

    let copied = run_script("shell/copy_for_spreadsheet.sh", &[], cli_output);
    let task_rows = copied
        .lines()
        .filter(|line| line.chars().any(|character| character != '\t'))
        .collect::<Vec<_>>();

    assert_eq!(task_rows.len(), 1);
    assert_eq!(
        task_rows[0].split('\t').nth(1),
        Some("22222222-2222-2222-2222-222222222222")
    );
}

#[test]
fn copy_for_spreadsheetは新しい論理日の最初のp列へ睡眠420分を算入する() {
    let cli_output = fs::read_to_string(repository_path(
        "tests/fixtures/spreadsheet/sleep-boundary-cli-output.txt",
    ))
    .expect("sleep boundary CLI output fixture exists");
    let copied = run_script("shell/copy_for_spreadsheet.sh", &[], &cli_output);
    let copied_rows: Vec<_> = copied
        .lines()
        .filter(|line| line.chars().any(|character| character != '\t'))
        .collect();
    let sleep_inds = ["0003", "0006", "0007", "0009"];

    assert_eq!(copied_rows.len(), 10);
    for (index, copied_row) in copied_rows.iter().enumerate() {
        let fields: Vec<_> = copied_row.split('\t').collect();
        let row = index + 3;
        let is_sleep_row = sleep_inds.contains(&fields[0]);
        let sleep_minutes = if is_sleep_row { "+420" } else { "" };
        assert_eq!(
            fields[13],
            if is_sleep_row { "F" } else { "" },
            "unexpected N flag for ind {}",
            fields[0]
        );
        assert_eq!(
            fields[15],
            format!(
                "=IF(OR(R{row}=\"W\", R{row}=\"d\"), L{row}, L{row}+TIME(0, G{row}{sleep_minutes}, 0))"
            ),
            "unexpected P formula for ind {}",
            fields[0]
        );
    }
}

#[test]
fn implementation_and_documentationはmanifestの重要な列契約を明記する() {
    let columns = parse_columns();
    let copy_script = fs::read_to_string(repository_path("shell/copy_for_spreadsheet.sh")).unwrap();
    let generate_script = fs::read_to_string(repository_path(
        "shell/generate_command_from_spreadsheet.sh",
    ))
    .unwrap();
    let apps_script = fs::read_to_string(repository_path("apps_script/main.js")).unwrap();
    let readme = fs::read_to_string(repository_path("README.md")).unwrap();
    let apps_readme = fs::read_to_string(repository_path("apps_script/README.md")).unwrap();

    assert!(copy_script.contains("for (i = 1; i <= 9; i++)"));
    assert!(copy_script.contains("gsub(/[[:space:]]+/, \" \", line)"));
    for (variable, name) in [
        ("task_id", "task_id"),
        ("task_name", "task_name"),
        ("finish_flag", "finish_flag"),
        ("finish_datetime", "finish_time"),
        ("should_extract", "should_extract"),
        ("defer_command", "defer_command"),
        ("actual_work_minutes", "actual_work_time"),
    ] {
        let column = column(&columns, name);
        assert!(generate_script.contains(&format!("{variable} = trim(${})", column.index)));
    }
    assert!(apps_script.contains(&format!("taskIdCol: {}", column(&columns, "task_id").index)));
    let sync_columns = columns
        .iter()
        .filter(|column| column.sync)
        .map(|column| column.index.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    assert!(apps_script.contains(&format!("syncCols: [{sync_columns}]")));
    assert!(apps_script.contains(&format!(
        "timeFormatRanges: [{}]",
        time_format_ranges(&columns).join(", ")
    )));
    assert!(readme.contains("spreadsheet_columns.tsv"));
    assert!(apps_readme.contains("spreadsheet_columns.tsv"));
}
