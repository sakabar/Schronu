use chrono::{Days, Local, Timelike};
use schronu::adapter::gateway::task_repository::TaskRepository;
use schronu::application::daily_capacity::try_logical_date;
use schronu::application::interface::TaskRepositoryTrait;
use schronu::entity::task::{Status, TaskHandle};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use uuid::Uuid;

#[path = "support/persistent_storage.rs"]
mod persistent_storage;

use persistent_storage::persistent_storage_bytes_excluding_process_lock;

struct CliFixture {
    root: PathBuf,
    storage: PathBuf,
    config: PathBuf,
}

impl CliFixture {
    fn seeded() -> Self {
        let root = std::env::temp_dir().join(format!(
            "schronu-cli-runtime-contract-{}",
            Uuid::new_v4().hyphenated()
        ));
        let storage = root.join("storage");
        fs::create_dir_all(&storage).unwrap();

        let busy_time_slots = root.join("busy_time_slots.yaml");
        fs::write(&busy_time_slots, busy_time_slots_yaml("13:00", 60)).unwrap();
        let config = root.join("schronu.yaml");
        fs::write(
            &config,
            format!("busy_time_slots_yaml_path: {}\n", busy_time_slots.display()),
        )
        .unwrap();

        let now = Local::now().with_nanosecond(0).unwrap();
        let task = TaskHandle::with_identity("CLI error終了対象", Uuid::new_v4(), now).unwrap();
        task.set_estimated_work_seconds(45 * 60).unwrap();
        task.set_actual_work_seconds(15 * 60).unwrap();
        let mut repository = TaskRepository::new(storage.to_str().unwrap());
        repository.sync_clock(now).unwrap();
        repository.load().unwrap();
        repository.start_new_project(task).unwrap();
        repository.save().unwrap();

        Self {
            root,
            storage,
            config,
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_schronu"))
            .args(args)
            .env("SCHRONU_STORAGE_DIR", &self.storage)
            .env("SCHRONU_CONFIG_PATH", &self.config)
            .output()
            .unwrap()
    }

    fn persistent_storage_bytes_excluding_process_lock(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let files = persistent_storage_bytes_excluding_process_lock(&self.storage);
        assert!(files.contains_key(Path::new(".revision")));
        assert!(files.keys().any(|path| path.ends_with("project.yaml")));
        files
    }
}

impl Drop for CliFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn cli_processのfinish時刻errorは終了code1で永続dataを変更しない() {
    let fixture = CliFixture::seeded();
    let storage_before = fixture.persistent_storage_bytes_excluding_process_lock();

    let output = fixture.run(&["終", "invalid"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "[Error] 入力エラー: finished_at: 日時が不正です (コマンド: 終, 使い方: 終 [今|HH:MM[:SS] [日付]])\n"
    );
    assert_eq!(
        fixture.persistent_storage_bytes_excluding_process_lock(),
        storage_before
    );
}

#[test]
fn cli_processの余分なargumentはcanonical診断と終了code1で永続dataを変更しない() {
    let fixture = CliFixture::seeded();
    let storage_before = fixture.persistent_storage_bytes_excluding_process_lock();

    let output = fixture.run(&["flatten", "extra"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "[Error] 入力エラー: arguments: 引数の個数が正しくありません (コマンド: 平, 使い方: 平)\n"
    );
    assert_eq!(
        fixture.persistent_storage_bytes_excluding_process_lock(),
        storage_before
    );
}

#[test]
fn cli_process_deferの日数と日付指定は固定予定を避けた時刻を保存する() {
    let specified_date = try_logical_date(Local::now())
        .unwrap()
        .checked_add_days(Days::new(4))
        .unwrap();
    let month_day = specified_date.format("%m/%d").to_string();
    let calendar_date = specified_date.format("%Y/%m/%d").to_string();
    for (args, offset_days) in [
        (&["後", "3日"][..], Some(3)),
        (&["後", "3", "日"], Some(3)),
        (&["defer", "3", "days"], Some(3)),
        (&["後", "明"], Some(1)),
        (&["後", month_day.as_str()], None),
        (&["defer", calendar_date.as_str()], None),
    ] {
        let fixture = CliFixture::seeded();
        fs::write(
            fixture.root.join("busy_time_slots.yaml"),
            busy_time_slots_yaml("05:30", 120),
        )
        .unwrap();

        let before = Local::now();
        let output = fixture.run(args);
        let after = Local::now();
        assert!(output.status.success(), "{args:?}: {output:?}");
        let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
        repository.reload_if_changed(after).unwrap();
        let task = repository.get_all_projects()[0];
        let expected = [before, after].map(|time| {
            let target = offset_days.map_or(specified_date, |days| {
                try_logical_date(time)
                    .unwrap()
                    .checked_add_days(Days::new(days))
                    .unwrap()
            });
            target.and_hms_opt(7, 30, 0).unwrap()
        });

        assert_eq!(task.get_orig_status().unwrap(), Status::Pending, "{args:?}");
        let pending_until = task.get_pending_until().unwrap().naive_local();
        assert!(
            expected.contains(&pending_until),
            "{args:?}: {pending_until}"
        );
    }
}

#[test]
fn cli_process_deferは7論理日に空きがなければ保存しない() {
    let fixture = CliFixture::seeded();
    fs::write(
        fixture.root.join("busy_time_slots.yaml"),
        busy_time_slots_yaml("06:00", 720),
    )
    .unwrap();
    fs::write(
        &fixture.config,
        "busy_time_slots_yaml_path: busy_time_slots.yaml\nend_of_day_offset_minutes: -360\n",
    )
    .unwrap();
    let before = fixture.persistent_storage_bytes_excluding_process_lock();

    let output = fixture.run(&["後", "明"]);

    assert!(String::from_utf8_lossy(&output.stdout).contains("7論理日に空き時間がありません"));
    assert_eq!(
        fixture.persistent_storage_bytes_excluding_process_lock(),
        before
    );
}

fn busy_time_slots_yaml(start: &str, minutes: i64) -> String {
    let mut yaml = String::from("days_of_week:\n");
    for day_of_week in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
        yaml.push_str(&format!(
            "  - day_of_week: {day_of_week}\n    busy_time_slots:\n      - start_time: '{start}'\n        duration_minutes: {minutes}\n        name: recurring-unavailable-time\n"
        ));
    }
    yaml
}

#[test]
fn cli新規繰返は設定開始基準と省略締切の明示設定優先を保存する() {
    use chrono::NaiveTime;
    for (configured, expected) in [
        (None, NaiveTime::from_hms_opt(1, 29, 59).unwrap()),
        (Some("19:00"), NaiveTime::from_hms_opt(19, 0, 0).unwrap()),
    ] {
        let fixture = CliFixture::seeded();
        let mut config = fs::read_to_string(&fixture.config).unwrap();
        config.push_str("start_of_day_time: '01:30'\nend_of_day_offset_minutes: -360\n");
        if let Some(value) = configured {
            config.push_str(&format!("default_deadline_time: '{value}'\n"));
        }
        fs::write(&fixture.config, config).unwrap();
        let output = fixture.run(&["繰", "recurrence default contract", "15", "7"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
        repository.sync_clock(Local::now()).unwrap();
        repository.load().unwrap();
        let root = repository.get_all_projects()[0];
        let source = root
            .get_children()
            .unwrap()
            .into_iter()
            .find(|task| task.get_repetition_interval_days_opt().unwrap().is_some())
            .unwrap();
        assert_eq!(
            source.get_repetition_day_start_time_opt().unwrap(),
            Some(NaiveTime::from_hms_opt(1, 30, 0).unwrap())
        );
        assert_eq!(
            source.get_repetition_start_time_opt().unwrap(),
            Some(NaiveTime::from_hms_opt(1, 30, 0).unwrap())
        );
        assert_eq!(
            source.get_repetition_deadline_time_opt().unwrap(),
            Some(expected)
        );
    }
}
