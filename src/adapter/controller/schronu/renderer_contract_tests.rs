use super::renderer::{
    format_band_day_row, format_spreadsheet_task_row, format_task_list_columns,
    format_task_list_row, format_task_list_task_row, render_display_model,
    render_display_model_with_mode, task_list_columns, AncestorTreeRow, BandDayRow, BandDisplay,
    BandDurations, CalendarAlertIssue, CalendarAlerts, CalendarDayRow, CalendarDisplay,
    CalendarSummary, DebugTreeRow, DisplayModel, ErrorCapturingWriter, FlattenDisplay,
    FlattenReason, FlattenReasonSummary, FlattenRow, FlattenUnresolvedDay, FocusDisplay,
    LeafTreeRow, MessageLevel, PackDisplay, PackRow, RenderMode, SchronuWriter, SpreadsheetTaskRow,
    TaskCategoryWorkSeconds, TaskListDisplay, TaskListIconMode, TaskListMetricsDisplay,
    TaskListRow, TaskListTaskKind, TaskListTaskRow, TreeDisplay,
};
use crate::application::routine_load::{RoutineLoadReport, RoutineLoadRow};
use crate::entity::task::{ProjectCategory, TaskAttr};
use chrono::{Local, NaiveDate, TimeZone, Weekday};
use std::collections::BTreeMap;
use std::io::Write;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

#[test]
fn routine_load_displayは共通集計値を固定列で描画する() {
    let display = DisplayModel::RoutineLoad(RoutineLoadReport {
        start_date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
        end_date: NaiveDate::from_ymd_opt(2026, 10, 30).unwrap(),
        horizon_day_count: 28,
        rows: vec![
            RoutineLoadRow {
                project_task_id: Uuid::from_u128(1),
                project_name: "生活".to_owned(),
                routine_task_id: Uuid::from_u128(2),
                routine_name: "週次家事".to_owned(),
                repetition_interval_days: 7,
                total_work_seconds: 4 * 60 * 60 + 20 * 60,
                occurrence_day_count: 4,
                average_work_seconds: 65 * 60,
                peak_date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
                peak_work_seconds: 80 * 60,
                duration_stddev_seconds: None,
                historical_mean_difference_seconds_by_date: Default::default(),
                work_seconds_by_date: BTreeMap::new(),
            },
            RoutineLoadRow {
                project_task_id: Uuid::from_u128(3),
                project_name: "非常に長いプロジェクト名".to_owned(),
                routine_task_id: Uuid::from_u128(4),
                routine_name: "月次レビュー".to_owned(),
                repetition_interval_days: 30,
                total_work_seconds: 123 * 60 * 60 + 45 * 60,
                occurrence_day_count: 28,
                average_work_seconds: 4 * 60 * 60 + 25 * 60,
                peak_date: NaiveDate::from_ymd_opt(2026, 10, 30).unwrap(),
                peak_work_seconds: 100 * 60 * 60,
                duration_stddev_seconds: None,
                historical_mean_difference_seconds_by_date: Default::default(),
                work_seconds_by_date: BTreeMap::new(),
            },
        ],
    });
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations[0],
        "newline:今日から27日後までの繰返負荷 (2026-10-03〜2026-10-30)"
    );
    let lines = writer.operations[1..]
        .iter()
        .map(|line| line.strip_prefix("newline:").unwrap())
        .collect::<Vec<_>>();
    let cells = [
        [
            "間隔",
            "28日合計",
            "発生日数",
            "1日平均",
            "プロジェクト / 繰返",
        ],
        ["7日", "04:20", "4日", "01:05", "生活 / 週次家事"],
        [
            "30日",
            "123:45",
            "28日",
            "04:25",
            "非常に長いプロジェクト名 / 月次レビュー",
        ],
    ];
    for column in 0..4 {
        let ends = lines
            .iter()
            .zip(cells.iter())
            .map(|(line, row)| {
                let start = line.find(row[column]).unwrap();
                UnicodeWidthStr::width(&line[..start]) + UnicodeWidthStr::width(row[column])
            })
            .collect::<Vec<_>>();
        assert!(
            ends.windows(2).all(|pair| pair[0] == pair[1]),
            "column {column}: {lines:?}"
        );
    }
    for (line, row) in lines.iter().zip(cells.iter()) {
        let positions = row
            .iter()
            .map(|cell| line.find(cell).unwrap())
            .collect::<Vec<_>>();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{line}");
    }
}

#[test]
fn routine_load_displayは空reportでも見出し幅と二空白区切りを使う() {
    let display = DisplayModel::RoutineLoad(RoutineLoadReport {
        start_date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
        end_date: NaiveDate::from_ymd_opt(2026, 10, 30).unwrap(),
        horizon_day_count: 28,
        rows: vec![],
    });
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations,
        [
            "newline:今日から27日後までの繰返負荷 (2026-10-03〜2026-10-30)",
            "newline:間隔  28日合計  発生日数  1日平均  プロジェクト / 繰返",
        ]
    );
}

#[test]
fn routine_load_displayは発生日数zeroの平均をplaceholderにする() {
    let display = DisplayModel::RoutineLoad(RoutineLoadReport {
        start_date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
        end_date: NaiveDate::from_ymd_opt(2026, 10, 30).unwrap(),
        horizon_day_count: 28,
        rows: vec![RoutineLoadRow {
            project_task_id: Uuid::from_u128(1),
            project_name: "生活".to_owned(),
            routine_task_id: Uuid::from_u128(2),
            routine_name: "不正fixture".to_owned(),
            repetition_interval_days: 7,
            total_work_seconds: 60,
            occurrence_day_count: 0,
            average_work_seconds: 0,
            peak_date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
            peak_work_seconds: 60,
            duration_stddev_seconds: None,
            historical_mean_difference_seconds_by_date: Default::default(),
            work_seconds_by_date: BTreeMap::new(),
        }],
    });
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert!(writer.operations.iter().any(|line| line.contains("--:--")));
}

#[test]
fn routine_load_displayは1日平均の1分未満を切り捨てる() {
    let display = DisplayModel::RoutineLoad(RoutineLoadReport {
        start_date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
        end_date: NaiveDate::from_ymd_opt(2026, 10, 30).unwrap(),
        horizon_day_count: 28,
        rows: vec![RoutineLoadRow {
            project_task_id: Uuid::from_u128(1),
            project_name: "生活".to_owned(),
            routine_task_id: Uuid::from_u128(2),
            routine_name: "端数のある繰返".to_owned(),
            repetition_interval_days: 1,
            total_work_seconds: 11 * 60,
            occurrence_day_count: 3,
            average_work_seconds: 3 * 60 + 40,
            peak_date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
            peak_work_seconds: 3 * 60 + 40,
            duration_stddev_seconds: None,
            historical_mean_difference_seconds_by_date: Default::default(),
            work_seconds_by_date: BTreeMap::new(),
        }],
    });
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    let row = writer
        .operations
        .iter()
        .find(|line| line.contains("端数のある繰返"))
        .unwrap();
    assert!(row.contains("00:03"), "{row}");
    assert!(!row.contains("00:04"), "{row}");
}

#[test]
fn spreadsheet_task_rowはaからjの10列を既存cli形式で出力する() {
    let row = SpreadsheetTaskRow {
        ind: "0001",
        task_id: "11111111-1111-1111-1111-111111111111",
        icon: "!",
        deadline: "____-01:20",
        estimated_datetime: "06/21(土)-18:40~19:20",
        rank: "0",
        estimated_minutes: "40",
        priority: "01",
        category: "維",
        task_name: "出力 の 確認",
    };

    let formatted = format_spreadsheet_task_row(&row);

    assert_eq!(
        formatted,
        "0001 11111111-1111-1111-1111-111111111111 ! ____-01:20 06/21(土)-18:40~19:20 0 40 01 維 出力 の 確認"
    );
    let columns = formatted.split_whitespace().collect::<Vec<_>>();
    assert_eq!(columns[0], "0001", "A列はind");
    assert_eq!(columns[5], "0", "F列はrank");
    assert_eq!(columns[7], "01", "H列はpriority");
    assert_eq!(columns[8], "維", "I列はcategory");
    assert_eq!(
        formatted.splitn(10, char::is_whitespace).nth(9),
        Some("出力 の 確認"),
        "J列はtask_name"
    );
}

#[test]
fn 同一taskの複数segmentは同じb列と異なるa列を出力する() {
    let task_id = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
    let scheduled_start = Local.with_ymd_and_hms(2026, 6, 21, 18, 0, 0).unwrap();
    let rows = [0, 1].map(|ind| TaskListTaskRow {
        ind,
        task_id,
        icon: "-".to_string(),
        deadline: "____-00:00".to_string(),
        scheduled_start,
        scheduled_end: scheduled_start + chrono::Duration::minutes(40),
        rank: 0,
        estimated_minutes: 40,
        priority: 1,
        project_category: Some(ProjectCategory::Sustaining),
        task_name: "分割task".to_string(),
        kind: TaskListTaskKind::NonRepetitive,
        has_deadline: true,
        give_up_candidate: false,
    });

    let identities = rows.map(|row| {
        let formatted =
            format_task_list_columns(&task_list_columns(&row, TaskListIconMode::Original));
        formatted
            .split_whitespace()
            .take(2)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    });

    assert_eq!(
        identities,
        [
            vec!["0000".to_string(), task_id.to_string()],
            vec!["0001".to_string(), task_id.to_string()],
        ]
    );
}

#[derive(Default)]
struct TraceWriter {
    operations: Vec<String>,
    flush_count: usize,
    supports_ansi_color: bool,
}

impl Write for TraceWriter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.operations
            .push(format!("raw:{}", String::from_utf8_lossy(buffer)));
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.flush_count += 1;
        Ok(())
    }
}

impl SchronuWriter for TraceWriter {
    fn writeln_newline(&mut self, message: &str) -> std::io::Result<()> {
        self.operations.push(format!("newline:{message}"));
        Ok(())
    }

    fn supports_ansi_color(&self) -> bool {
        self.supports_ansi_color
    }
}

#[test]
fn semantic_treeはraw改行とwriter固有newlineとansi文字列とflush順を保持する() {
    let display = DisplayModel::Tree(TreeDisplay::Debug {
        rows: vec![
            DebugTreeRow {
                debug: "\x1b[31mraw".to_string(),
            },
            DebugTreeRow {
                debug: "line".to_string(),
            },
            DebugTreeRow {
                debug: "tail".to_string(),
            },
        ],
    });
    let mut writer = TraceWriter::default();
    assert!(!writer.supports_ansi_color());
    render_display_model_with_mode(&mut writer, &display, RenderMode::Flushed).unwrap();
    assert_eq!(
        writer.operations,
        [
            "raw:\n",
            "newline:\x1b[31mraw",
            "newline:line",
            "newline:tail",
            "raw:\n",
        ]
    );
    assert_eq!(writer.flush_count, 1);
}

#[test]
fn render_modeは本文を同じ順序で描画してflush有無だけを切り替える() {
    let display = DisplayModel::Tree(TreeDisplay::Debug {
        rows: vec![
            DebugTreeRow {
                debug: "\x1b[31mraw".to_string(),
            },
            DebugTreeRow {
                debug: "line".to_string(),
            },
            DebugTreeRow {
                debug: "tail".to_string(),
            },
        ],
    });
    let expected_operations = [
        "raw:\n",
        "newline:\x1b[31mraw",
        "newline:line",
        "newline:tail",
        "raw:\n",
    ];

    let mut unflushed_writer = TraceWriter::default();
    render_display_model_with_mode(&mut unflushed_writer, &display, RenderMode::Unflushed).unwrap();
    assert_eq!(unflushed_writer.operations, expected_operations);
    assert_eq!(unflushed_writer.flush_count, 0);

    let mut flushed_writer = TraceWriter::default();
    render_display_model_with_mode(&mut flushed_writer, &display, RenderMode::Flushed).unwrap();
    assert_eq!(flushed_writer.operations, expected_operations);
    assert_eq!(flushed_writer.flush_count, 1);
}

struct FlushFailingWriter {
    operations: Vec<String>,
}

impl Write for FlushFailingWriter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.operations
            .push(format!("raw:{}", String::from_utf8_lossy(buffer)));
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "render mode flush failure",
        ))
    }
}

impl SchronuWriter for FlushFailingWriter {
    fn writeln_newline(&mut self, message: &str) -> std::io::Result<()> {
        self.operations.push(format!("newline:{message}"));
        Ok(())
    }
}

#[test]
fn render_modeは本文後のflush_errorと部分出力を保持する() {
    let display = DisplayModel::Message {
        level: MessageLevel::Plain,
        text: "before flush".to_string(),
    };
    let mut writer = FlushFailingWriter {
        operations: Vec::new(),
    };

    let error =
        render_display_model_with_mode(&mut writer, &display, RenderMode::Flushed).unwrap_err();

    assert_eq!(writer.operations, ["newline:before flush"]);
    assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    assert_eq!(error.to_string(), "render mode flush failure");
}

#[test]
fn semantic_message_sequenceはlevelとwriter固有newlineの順序を保持する() {
    let display = DisplayModel::Sequence(vec![
        DisplayModel::Message {
            level: MessageLevel::Plain,
            text: "plain".to_string(),
        },
        DisplayModel::Message {
            level: MessageLevel::Info,
            text: "information".to_string(),
        },
        DisplayModel::Message {
            level: MessageLevel::Warn,
            text: "warning".to_string(),
        },
        DisplayModel::Message {
            level: MessageLevel::Critical,
            text: "critical".to_string(),
        },
        DisplayModel::Message {
            level: MessageLevel::Error,
            text: "failure".to_string(),
        },
    ]);
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations,
        [
            "newline:plain",
            "newline:[Info] information",
            "newline:[Warn] warning",
            "newline:[Crit] critical",
            "newline:[Error] failure",
        ]
    );
}

#[test]
fn task_list_metricsはtyped値から既存4行と末尾空行を生成する() {
    let display = DisplayModel::TaskListMetrics(TaskListMetricsDisplay {
        busy_minutes: 95,
        lambda_minutes: 155,
        estimated_finish_at: Local.with_ymd_and_hms(2026, 8, 27, 1, 2, 3).unwrap(),
        non_repetitive_work_hours: 1.25,
        repetitive_work_hours: 0.75,
        free_hours: -2.5,
        rho: 1.25,
        non_repetitive_rho: 0.50,
        lq: None,
        non_repetitive_lq: Some(2.0),
    });
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations,
        [
            "newline:残り拘束時間は1.6時間です",
            "newline:完了見込み日時は2.6時間後の2026/08/27 01:02:03です",
            "newline:rep ρ = (1.25 + 0.75) / (1.25 + 0.75 - 2 - 30/60) = 1.25, Lq = inf",
            "newline:one ρ = (1.25 + 0.00) / (1.25 + 0.00 - 2 - 30/60) = 0.50, Lq = 2.0",
            "newline:",
        ]
    );
}

#[test]
fn task_list_metricsは余暇の正値とゼロを正符号で描画する() {
    for (free_hours, expected_free_term) in [(11.5, "+ 11 + 30/60"), (0.0, "+ 0 + 0/60")] {
        let display = DisplayModel::TaskListMetrics(TaskListMetricsDisplay {
            busy_minutes: 60,
            lambda_minutes: 120,
            estimated_finish_at: Local.with_ymd_and_hms(2026, 8, 27, 3, 4, 5).unwrap(),
            non_repetitive_work_hours: 2.0,
            repetitive_work_hours: 1.0,
            free_hours,
            rho: 0.75,
            non_repetitive_rho: 0.25,
            lq: Some(1.5),
            non_repetitive_lq: None,
        });
        let mut writer = TraceWriter::default();

        render_display_model(&mut writer, &display).unwrap();

        assert_eq!(
            writer.operations,
            [
                "newline:残り拘束時間は1.0時間です".to_string(),
                "newline:完了見込み日時は2.0時間後の2026/08/27 03:04:05です".to_string(),
                format!(
                    "newline:rep ρ = (2.00 + 1.00) / (2.00 + 1.00 {expected_free_term}) = 0.75, Lq = 1.5"
                ),
                format!(
                    "newline:one ρ = (2.00 + 0.00) / (2.00 + 0.00 {expected_free_term}) = 0.25, Lq = inf"
                ),
                "newline:".to_string(),
            ]
        );
    }
}

#[test]
fn tree_displayはtyped_rowから既存のraw空行とwriter固有newlineを生成する() {
    let root_id = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
    let child_id = Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap();
    let display = DisplayModel::Sequence(vec![
        DisplayModel::Tree(TreeDisplay::Debug {
            rows: vec![
                DebugTreeRow {
                    debug: "[ ] debug root".to_string(),
                },
                DebugTreeRow {
                    debug: "    [-] debug child".to_string(),
                },
            ],
        }),
        DisplayModel::Tree(TreeDisplay::Ancestors {
            rows: vec![
                AncestorTreeRow {
                    level: 0,
                    task_id: root_id,
                    first_available_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
                    estimated_minutes: 30,
                    name: "root".to_string(),
                },
                AncestorTreeRow {
                    level: 2,
                    task_id: child_id,
                    first_available_date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
                    estimated_minutes: 15,
                    name: "child".to_string(),
                },
            ],
        }),
        DisplayModel::Tree(TreeDisplay::Leaves {
            rows: vec![
                LeafTreeRow {
                    remaining_count: 2,
                    project_name: "project A".to_string(),
                    task_debug: "TaskAttr { name: \"first\" }".to_string(),
                },
                LeafTreeRow {
                    remaining_count: 1,
                    project_name: "project B".to_string(),
                    task_debug: "TaskAttr { name: \"second\" }".to_string(),
                },
            ],
        }),
    ]);
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations,
        [
            "raw:\n",
            "newline:[ ] debug root",
            "newline:    [-] debug child",
            "raw:\n",
            "raw:\n",
            "newline:11111111-1111-1111-1111-111111111111 [2026/08/23] 30m root",
            "newline:    `-- 22222222-2222-2222-2222-222222222222 [2026/08/24] 15m child",
            "newline:",
            "newline:2\tproject A\tTaskAttr { name: \"first\" }",
            "newline:1\tproject B\tTaskAttr { name: \"second\" }",
            "newline:",
        ]
    );
}

#[test]
fn task_list_displayはtyped_rowからa_j列とカテゴリ集計を既存順序で生成する() {
    let first_task_id = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
    let second_task_id = Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap();
    let display = DisplayModel::TaskList(TaskListDisplay {
        rows: vec![
            TaskListRow::Task(TaskListTaskRow {
                ind: 1,
                task_id: first_task_id,
                icon: "!".to_string(),
                deadline: "____-01:20".to_string(),
                scheduled_start: Local.with_ymd_and_hms(2026, 8, 23, 9, 0, 0).unwrap(),
                scheduled_end: Local.with_ymd_and_hms(2026, 8, 23, 9, 40, 0).unwrap(),
                rank: 0,
                estimated_minutes: 40,
                priority: 1,
                project_category: Some(ProjectCategory::Sustaining),
                task_name: "出力 の 確認".to_string(),
                kind: TaskListTaskKind::NonRepetitive,
                has_deadline: true,
                give_up_candidate: true,
            }),
            TaskListRow::Gap { minutes: 15 },
            TaskListRow::DayGap { days: 2 },
            TaskListRow::DateBoundary,
            TaskListRow::Message {
                text: "予定外の案内".to_string(),
            },
            TaskListRow::Task(TaskListTaskRow {
                ind: 2,
                task_id: second_task_id,
                icon: "/".to_string(),
                deadline: "____/__/__".to_string(),
                scheduled_start: Local.with_ymd_and_hms(2026, 8, 23, 10, 0, 0).unwrap(),
                scheduled_end: Local.with_ymd_and_hms(2026, 8, 23, 10, 5, 0).unwrap(),
                rank: 3,
                estimated_minutes: 5,
                priority: 8,
                project_category: None,
                task_name: "短い task".to_string(),
                kind: TaskListTaskKind::NonRepetitive,
                has_deadline: false,
                give_up_candidate: false,
            }),
        ],
        category_work_seconds: vec![
            TaskCategoryWorkSeconds {
                project_category: Some(ProjectCategory::Earning),
                seconds: 3600,
            },
            TaskCategoryWorkSeconds {
                project_category: Some(ProjectCategory::Sustaining),
                seconds: 0,
            },
            TaskCategoryWorkSeconds {
                project_category: Some(ProjectCategory::Recovery),
                seconds: 0,
            },
            TaskCategoryWorkSeconds {
                project_category: Some(ProjectCategory::Investment),
                seconds: 1800,
            },
            TaskCategoryWorkSeconds {
                project_category: Some(ProjectCategory::Consumption),
                seconds: 0,
            },
            TaskCategoryWorkSeconds {
                project_category: None,
                seconds: 1800,
            },
        ],
        category_denominator_seconds: 7200,
    });
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();
    let date_boundary_operation = format!("newline:{}", "-".repeat(88));

    assert_eq!(
        writer.operations,
        [
            "newline:0001 11111111-1111-1111-1111-111111111111 A ____-01:20 08/23(日)-09:00~09:40 0 40 01 維 出力 の 確認",
            "newline:---- ------------------------------------ - ---------- --------------------- - -- -- 15分間の空き時間",
            format!(
                "newline:{}2日間の空き時間{}",
                "-".repeat(88),
                "-".repeat(54)
            )
            .as_str(),
            date_boundary_operation.as_str(),
            "newline:予定外の案内",
            "newline:0002 22222222-2222-2222-2222-222222222222 / ____/__/__ 08/23(日)-10:00~10:05 3 05 08 _ 短い task",
            "newline:",
            "newline:予定カテゴリ: 獲得 1.0時間(50% | 50%) / 維持 0.0時間(0% | 50%) / 回復 0.0時間(0% | 50%) / 投資 0.5時間(25% | 75%) / 消費 0.0時間(0% | 75%) / 未分類 0.5時間(25% | 100%)",
            "newline:",
        ]
    );

    let first_task_line = writer.operations[0]
        .strip_prefix("newline:")
        .expect("task row must use writer-specific newline");
    let columns = first_task_line
        .splitn(10, char::is_whitespace)
        .collect::<Vec<_>>();
    assert_eq!(columns.len(), 10, "Spreadsheet連携はA-Jの10列");
    assert_eq!(columns[8], "維", "I列はcategory");
    assert_eq!(columns[9], "出力 の 確認", "J列はtask_name");
}

#[test]
fn task_list_displayの空き日区切りは88本の後へ説明を挟んで157マスに揃える() {
    let date_boundary = format_task_list_row(&TaskListRow::DateBoundary);

    assert_eq!(date_boundary, "-".repeat(88));
    assert_eq!(UnicodeWidthStr::width(date_boundary.as_str()), 88);
    for (days, trailing_hyphen_count) in [(2, 54), (12, 53)] {
        let day_gap = format_task_list_row(&TaskListRow::DayGap { days });
        assert_eq!(
            day_gap,
            format!(
                "{}{days}日間の空き時間{}",
                "-".repeat(88),
                "-".repeat(trailing_hyphen_count)
            )
        );
        assert_eq!(UnicodeWidthStr::width(day_gap.as_str()), 157);
    }
}

#[test]
fn task_list_displayはansi有効時に単発task名と締切超過を帯配色で表示する() {
    let task_id = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
    let display = DisplayModel::TaskList(TaskListDisplay {
        rows: vec![TaskListRow::Task(TaskListTaskRow {
            ind: 1,
            task_id,
            icon: "v".to_string(),
            deadline: "+00:10____".to_string(),
            scheduled_start: Local.with_ymd_and_hms(2026, 8, 23, 9, 0, 0).unwrap(),
            scheduled_end: Local.with_ymd_and_hms(2026, 8, 23, 9, 40, 0).unwrap(),
            rank: 0,
            estimated_minutes: 40,
            priority: 1,
            project_category: Some(ProjectCategory::Sustaining),
            task_name: "単発task".to_string(),
            kind: TaskListTaskKind::NonRepetitive,
            has_deadline: true,
            give_up_candidate: false,
        })],
        category_work_seconds: vec![],
        category_denominator_seconds: 0,
    });
    let mut writer = TraceWriter {
        supports_ansi_color: true,
        ..TraceWriter::default()
    };

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations[0],
        format!(
            "newline:0001 {task_id} \x1b[38;5;196mv\x1b[39m \x1b[38;5;196m+00:10____\x1b[39m 08/23(日)-09:00~09:40 0 40 01 維 \x1b[38;5;208m単発task\x1b[39m"
        )
    );
}

#[test]
fn task_list_displayは種別ごとのtask名と今日以降の締切を指定色で表示する() {
    let scheduled_start = Local.with_ymd_and_hms(2026, 8, 23, 9, 0, 0).unwrap();
    let rows = [
        (TaskListTaskKind::Fixed, "!", "____-01:20", "固定task"),
        (TaskListTaskKind::Repetitive, "-", "_____-001D", "繰返task"),
        (
            TaskListTaskKind::NonRepetitive,
            "-",
            "____/__/__",
            "単発task",
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(ind, (kind, icon, deadline, task_name))| {
        TaskListRow::Task(TaskListTaskRow {
            ind,
            task_id: Uuid::from_u128(ind as u128 + 1),
            icon: icon.to_string(),
            deadline: deadline.to_string(),
            scheduled_start,
            scheduled_end: scheduled_start + chrono::Duration::minutes(15),
            rank: 0,
            estimated_minutes: 15,
            priority: 0,
            project_category: None,
            task_name: task_name.to_string(),
            kind,
            has_deadline: deadline != "____/__/__",
            give_up_candidate: false,
        })
    })
    .collect();
    let display = DisplayModel::TaskList(TaskListDisplay {
        rows,
        category_work_seconds: vec![],
        category_denominator_seconds: 0,
    });
    let mut writer = TraceWriter {
        supports_ansi_color: true,
        ..TraceWriter::default()
    };

    render_display_model(&mut writer, &display).unwrap();

    assert!(
        writer.operations[0].contains("\x1b[38;5;214m!\x1b[39m \x1b[38;5;214m____-01:20\x1b[39m")
    );
    assert!(writer.operations[0].ends_with("\x1b[38;5;127m固定task\x1b[39m"));
    assert!(writer.operations[1].contains("- \x1b[38;5;34m_____-001D\x1b[39m"));
    assert!(writer.operations[1].ends_with("\x1b[38;5;33m繰返task\x1b[39m"));
    assert!(writer.operations[2].contains("- ____/__/__"));
    assert!(writer.operations[2].ends_with("\x1b[38;5;208m単発task\x1b[39m"));
}

#[test]
fn task_list_displayは警告iconだけを意味別の色で表示する() {
    let scheduled_start = Local.with_ymd_and_hms(2026, 8, 23, 9, 0, 0).unwrap();
    let rows = [
        ("v", "+00:10____", false),
        ("!", "____-01:20", false),
        ("v", "+00:10____", true),
        ("/", "____/__/__", false),
        ("-", "____/__/__", false),
    ]
    .into_iter()
    .enumerate()
    .map(|(ind, (icon, deadline, give_up_candidate))| {
        TaskListRow::Task(TaskListTaskRow {
            ind,
            task_id: Uuid::from_u128(ind as u128 + 1),
            icon: icon.to_string(),
            deadline: deadline.to_string(),
            scheduled_start,
            scheduled_end: scheduled_start + chrono::Duration::minutes(15),
            rank: 0,
            estimated_minutes: 15,
            priority: 0,
            project_category: None,
            task_name: format!("task{ind}"),
            kind: TaskListTaskKind::NonRepetitive,
            has_deadline: deadline != "____/__/__",
            give_up_candidate,
        })
    })
    .collect();
    let display = DisplayModel::TaskList(TaskListDisplay {
        rows,
        category_work_seconds: vec![],
        category_denominator_seconds: 0,
    });
    let mut writer = TraceWriter {
        supports_ansi_color: true,
        ..TraceWriter::default()
    };

    render_display_model(&mut writer, &display).unwrap();

    assert!(
        writer.operations[0].contains("\x1b[38;5;196mv\x1b[39m \x1b[38;5;196m+00:10____\x1b[39m")
    );
    assert!(
        writer.operations[1].contains("\x1b[38;5;214m!\x1b[39m \x1b[38;5;214m____-01:20\x1b[39m")
    );
    assert!(
        writer.operations[2].contains("\x1b[38;5;129mA\x1b[39m \x1b[38;5;196m+00:10____\x1b[39m")
    );
    assert!(writer.operations[3].contains(" / ____/__/__"));
    assert!(writer.operations[4].contains(" - ____/__/__"));
}

#[test]
fn task_list_displayはansi無効時に従来のa_j列と完全一致する() {
    let task_id = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
    let row = TaskListTaskRow {
        ind: 1,
        task_id,
        icon: "v".to_string(),
        deadline: "+00:10____".to_string(),
        scheduled_start: Local.with_ymd_and_hms(2026, 8, 23, 9, 0, 0).unwrap(),
        scheduled_end: Local.with_ymd_and_hms(2026, 8, 23, 9, 40, 0).unwrap(),
        rank: 0,
        estimated_minutes: 40,
        priority: 1,
        project_category: Some(ProjectCategory::Sustaining),
        task_name: "単発task".to_string(),
        kind: TaskListTaskKind::NonRepetitive,
        has_deadline: true,
        give_up_candidate: false,
    };
    let expected = format_task_list_task_row(&row);
    let display = DisplayModel::TaskList(TaskListDisplay {
        rows: vec![TaskListRow::Task(row)],
        category_work_seconds: vec![],
        category_denominator_seconds: 0,
    });
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(writer.operations[0], format!("newline:{expected}"));
    assert!(!writer.operations[0].contains("\x1b["));
}

#[test]
fn task_list_icon_modeは同じgive_up候補の検索iconと表示iconを区別する() {
    let row = TaskListTaskRow {
        ind: 1,
        task_id: Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap(),
        icon: "!".to_string(),
        deadline: "____-01:20".to_string(),
        scheduled_start: Local.with_ymd_and_hms(2026, 8, 23, 9, 0, 0).unwrap(),
        scheduled_end: Local.with_ymd_and_hms(2026, 8, 23, 9, 40, 0).unwrap(),
        rank: 0,
        estimated_minutes: 40,
        priority: 1,
        project_category: Some(ProjectCategory::Sustaining),
        task_name: "give-up候補".to_string(),
        kind: TaskListTaskKind::NonRepetitive,
        has_deadline: true,
        give_up_candidate: true,
    };

    let search_text =
        format_task_list_columns(&task_list_columns(&row, TaskListIconMode::Original));
    let display_text = format_task_list_columns(&task_list_columns(
        &row,
        TaskListIconMode::ApplyGiveUpCandidate,
    ));

    assert!(search_text.contains(" ! ____-01:20"), "{search_text}");
    assert!(display_text.contains(" A ____-01:20"), "{display_text}");
}

#[test]
fn calendar_displayはtyped日別値を逆順と週区切りとsummaryとalertへ描画する() {
    let summary = CalendarSummary {
        last_synced_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
        first_caught_up_date: NaiveDate::from_ymd_opt(2026, 8, 25).unwrap(),
        first_leeway_date: NaiveDate::from_ymd_opt(2026, 8, 26).unwrap(),
        first_leeway_minutes: -90,
        max_accumulated_free_diff_minutes: 125,
        max_accumulated_free_diff_date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
        max_accumulated_rho_diff: 1.25,
        max_accumulated_rho_diff_date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
    };
    let rows = vec![
        CalendarDayRow {
            date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
            free_time_minutes: 600,
            free_time_diff_minutes: -90,
            adjustable_work_seconds: 0,
            rho_diff: -0.25,
            rho_goal_diff_hours: -1.25,
            accumulated_rho_goal_diff_minutes: -125,
            deadline_diff_seconds: -5400,
            deadline_ratio: -0.15,
            accumulated_free_diff_minutes: -95,
            non_repetitive_free_minutes: 480,
            accumulated_rho_diff: -0.20,
            task_count: 2,
        },
        CalendarDayRow {
            date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
            free_time_minutes: 300,
            free_time_diff_minutes: 135,
            adjustable_work_seconds: 3600,
            rho_diff: 0.50,
            rho_goal_diff_hours: 0.75,
            accumulated_rho_goal_diff_minutes: 70,
            deadline_diff_seconds: 7200,
            deadline_ratio: 0.40,
            accumulated_free_diff_minutes: 125,
            non_repetitive_free_minutes: -30,
            accumulated_rho_diff: 1.25,
            task_count: 12,
        },
        CalendarDayRow {
            date: NaiveDate::from_ymd_opt(2026, 8, 25).unwrap(),
            free_time_minutes: 90,
            free_time_diff_minutes: -1,
            adjustable_work_seconds: 900,
            rho_diff: -1.00,
            rho_goal_diff_hours: 3599.0 / 3600.0,
            accumulated_rho_goal_diff_minutes: -1,
            deadline_diff_seconds: 3599,
            deadline_ratio: 0.01,
            accumulated_free_diff_minutes: -1,
            non_repetitive_free_minutes: 0,
            accumulated_rho_diff: 2.50,
            task_count: 99,
        },
    ];
    let display = DisplayModel::Calendar(CalendarDisplay {
        rows: rows.clone(),
        blank_line_weekday: Weekday::Mon,
        summary: summary.clone(),
        alerts: CalendarAlerts {
            today_deadline_issue: Some(CalendarAlertIssue {
                affected_count: 3,
                first_affected_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
                max_overrun_seconds: 15 * 60,
            }),
            today_capacity_issue: Some(CalendarAlertIssue {
                affected_count: 1,
                first_affected_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
                max_overrun_seconds: 8 * 60,
            }),
            has_today_new_task_leeway: false,
            tomorrow_deadline_issue: Some(CalendarAlertIssue {
                affected_count: 1,
                first_affected_date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
                max_overrun_seconds: 15 * 60,
            }),
            tomorrow_capacity_issue: Some(CalendarAlertIssue {
                affected_count: 1,
                first_affected_date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
                max_overrun_seconds: (60 + 44) * 60,
            }),
            weekly_deadline_issue: Some(CalendarAlertIssue {
                affected_count: 2,
                first_affected_date: NaiveDate::from_ymd_opt(2026, 8, 25).unwrap(),
                max_overrun_seconds: (3 * 60 + 54) * 60,
            }),
            weekly_capacity_issue: Some(CalendarAlertIssue {
                affected_count: 3,
                first_affected_date: NaiveDate::from_ymd_opt(2026, 8, 25).unwrap(),
                max_overrun_seconds: (2 * 60 + 33) * 60,
            }),
        },
    });
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations,
        [
            "newline:2026-08-25(火)\t 1.5時間\t-0時間01分(17%)\t-1.00\t 0時間60分\t-00時間01分\t 0時間59分\t 0.01\t-00時間01分\t 00時間00分\t 2.50\t99[タスク]",
            "newline:2026-08-24(月)\t 5.0時間\t 2時間15分(20%)\t 0.50\t 0時間45分\t 01時間10分\t 2時間00分\t 0.40\t 02時間05分\t-00時間30分\t 1.25\t12[タスク]",
            "newline:",
            "newline:2026-08-23(日)\t10.0時間\t-1時間30分     \t-0.25\t-1時間15分\t-02時間05分\t-1時間30分\t-0.15\t-01時間35分\t 08時間00分\t-0.20\t02[タスク]",
            "newline:日          \t空          \t空差      \t空差比\t余差    \t余差累    \t〆差      \t〆差比\t空差累    \t単発余暇\t空差累比\tタスク数",
            "newline:",
            "newline:今のタスクが片付く日付: 2日後の2026-08-25",
            "newline:最大の累積時間:  02時間05分 (2026-08-24), 最大のrhoの差: 1.25 (2026-08-24), 次にタスクを積める日付: 3日後の2026-08-26 (-1時間30分)",
            "newline:",
            "newline:[Crit] 【今日までの】〆切に間に合わないタスクが3件あります。最初の対象日: 2026-08-23, 最大超過: 0時間15分。【ただちに】`全 超`で対象を確認し、予定を前倒しするか〆切を調整してください。",
            "newline:[Crit] 【今日の】終了予定時刻を0時間08分超過します。【ただちに】`尾`で候補を確認し、予定を減らすか明日以降へ延期してください。",
            "newline:[Warn] 【明日の】〆切に間に合わないタスクが1件あります。対象日: 2026-08-24, 最大超過: 0時間15分。【今日中に】`全 超`で対象を確認し、予定を前倒しするか〆切を調整してください。",
            "newline:[Warn] 【明日の】終了予定時刻を1時間44分超過します。【今日中に】`尾 明`で候補を確認し、予定を減らすかあさって以降へ延期してください。",
            "newline:[Warn] 【7日以内の】〆切に間に合わないタスクが2件あります。最初の対象日: 2026-08-25, 最大超過: 3時間54分。【近々】`全 超`で対象を確認し、予定を前倒しするか〆切を調整してください。",
            "newline:[Warn] 【7日以内の】終了予定時刻を超過する日が3日あります。最初の超過日: 2026-08-25, 最大超過: 2時間33分。【近々】`尾 週`で候補を確認し、予定を減らすか7日後以降へ延期してください。",
            "newline:",
        ]
    );

    let mut tight_writer = TraceWriter::default();
    render_display_model(
        &mut tight_writer,
        &DisplayModel::Calendar(CalendarDisplay {
            rows: rows.clone(),
            blank_line_weekday: Weekday::Mon,
            summary: summary.clone(),
            alerts: CalendarAlerts {
                today_deadline_issue: None,
                today_capacity_issue: None,
                has_today_new_task_leeway: false,
                tomorrow_deadline_issue: None,
                tomorrow_capacity_issue: None,
                weekly_deadline_issue: None,
                weekly_capacity_issue: None,
            },
        }),
    )
    .unwrap();
    assert_eq!(
        &tight_writer.operations[tight_writer.operations.len() - 2..],
        [
            "newline:[Warn] 脇道に逸れずに予定の遂行をしてください。見積もりを間違えたり突発タスクが発生したりした場合に終了予定時刻に間に合わなくなる可能性があります。",
            "newline:",
        ]
    );

    let mut healthy_writer = TraceWriter::default();
    render_display_model(
        &mut healthy_writer,
        &DisplayModel::Calendar(CalendarDisplay {
            rows,
            blank_line_weekday: Weekday::Mon,
            summary,
            alerts: CalendarAlerts {
                today_deadline_issue: None,
                today_capacity_issue: None,
                has_today_new_task_leeway: true,
                tomorrow_deadline_issue: None,
                tomorrow_capacity_issue: None,
                weekly_deadline_issue: None,
                weekly_capacity_issue: None,
            },
        }),
    )
    .unwrap();
    assert_eq!(
        &healthy_writer.operations[healthy_writer.operations.len() - 2..],
        [
            "newline:[Info] 順調です。突発タスクに対応したり1日の終わり際にタスクを新しく積んだりする余裕があります。ひとまずは脇道に逸れずに予定の遂行をしてください。",
            "newline:",
        ]
    );
}

#[test]
fn calendar_displayは日別rowが空でもfooterとsummaryとhealthy_alertを描画する() {
    let display = DisplayModel::Calendar(CalendarDisplay {
        rows: vec![],
        blank_line_weekday: Weekday::Mon,
        summary: CalendarSummary {
            last_synced_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
            first_caught_up_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
            first_leeway_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
            first_leeway_minutes: -30,
            max_accumulated_free_diff_minutes: -65,
            max_accumulated_free_diff_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
            max_accumulated_rho_diff: -0.50,
            max_accumulated_rho_diff_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
        },
        alerts: CalendarAlerts {
            today_deadline_issue: None,
            today_capacity_issue: None,
            has_today_new_task_leeway: true,
            tomorrow_deadline_issue: None,
            tomorrow_capacity_issue: None,
            weekly_deadline_issue: None,
            weekly_capacity_issue: None,
        },
    });
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations,
        [
            "newline:日          \t空          \t空差      \t空差比\t余差    \t余差累    \t〆差      \t〆差比\t空差累    \t単発余暇\t空差累比\tタスク数",
            "newline:",
            "newline:今のタスクが片付く日付: 0日後の2026-08-23",
            "newline:最大の累積時間: -01時間05分 (2026-08-23), 最大のrhoの差: -0.50 (2026-08-23), 次にタスクを積める日付: 0日後の2026-08-23 (-0時間30分)",
            "newline:",
            "newline:[Info] 順調です。突発タスクに対応したり1日の終わり際にタスクを新しく積んだりする余裕があります。ひとまずは脇道に逸れずに予定の遂行をしてください。",
            "newline:",
        ]
    );
}

fn band_display_fixture() -> BandDisplay {
    BandDisplay {
        rows: vec![
            BandDayRow {
                date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
                accumulated_rho_diff_seconds: 62 * 60,
                accumulated_free_diff_seconds: -(3 * 60 + 4) * 60,
                durations: BandDurations {
                    unavailable_seconds: 15 * 60,
                    elapsed_seconds: 30 * 60,
                    repetitive_seconds: 45 * 60,
                    non_repetitive_seconds: 60 * 60,
                    rho_leeway_seconds: 75 * 60,
                },
            },
            BandDayRow {
                date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
                accumulated_rho_diff_seconds: -(7 * 60 + 8) * 60,
                accumulated_free_diff_seconds: (46 * 60 + 9) * 60,
                durations: BandDurations {
                    unavailable_seconds: 450 * 60,
                    elapsed_seconds: 800 * 60,
                    repetitive_seconds: 476 * 60,
                    non_repetitive_seconds: 40 * 60,
                    rho_leeway_seconds: 0,
                },
            },
        ],
        summary: CalendarSummary {
            last_synced_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
            first_caught_up_date: NaiveDate::from_ymd_opt(2026, 8, 25).unwrap(),
            first_leeway_date: NaiveDate::from_ymd_opt(2026, 8, 26).unwrap(),
            first_leeway_minutes: -90,
            max_accumulated_free_diff_minutes: 125,
            max_accumulated_free_diff_date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
            max_accumulated_rho_diff: 1.25,
            max_accumulated_rho_diff_date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
        },
        alerts: CalendarAlerts {
            today_deadline_issue: None,
            today_capacity_issue: None,
            has_today_new_task_leeway: true,
            tomorrow_deadline_issue: None,
            tomorrow_capacity_issue: None,
            weekly_deadline_issue: None,
            weekly_capacity_issue: None,
        },
    }
}

#[test]
fn band_displayは96segmentと超過と逆順と週区切りとsummary_alertを描画する() {
    let display = DisplayModel::Band(band_display_fixture());
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations,
        [
            "newline:凡例: # 利用不可  x 経過済み  = 繰返  - 単発  : 余差  . 空き  > 超過  (1文字=15分)",
            "newline:",
            &format!(
                "newline:2026-08-24(月) -07:08 +46:09 [{}{}{}]{}",
                "#".repeat(30),
                "x".repeat(53),
                "=".repeat(13),
                ">".repeat(22),
            ),
            "newline:",
            &format!(
                "newline:2026-08-23(日) +01:02 -03:04 [{}{}{}{}{}{}]",
                "#",
                "x".repeat(2),
                "=".repeat(3),
                "-".repeat(4),
                ":".repeat(5),
                ".".repeat(81),
            ),
            "newline:",
            "newline:今のタスクが片付く日付: 2日後の2026-08-25",
            "newline:最大の累積時間:  02時間05分 (2026-08-24), 最大のrhoの差: 1.25 (2026-08-24), 次にタスクを積める日付: 3日後の2026-08-26 (-1時間30分)",
            "newline:",
            "newline:[Info] 順調です。突発タスクに対応したり1日の終わり際にタスクを新しく積んだりする余裕があります。ひとまずは脇道に逸れずに予定の遂行をしてください。",
            "newline:",
        ]
    );
    let rows = &writer.operations[2..=4];
    assert_eq!(rows[0].matches('[').count(), 1);
    assert_eq!(
        rows[2].split(['[', ']']).nth(1).unwrap().chars().count(),
        96
    );
    assert!(!writer
        .operations
        .iter()
        .any(|operation| operation.contains("\x1b[")));
}

#[test]
fn band_displayはterminalで凡例と帯の7記号を既存ansi色で描画する() {
    let display = DisplayModel::Band(band_display_fixture());
    let mut writer = TraceWriter {
        supports_ansi_color: true,
        ..TraceWriter::default()
    };
    let color = |value: u8, symbols: &str| format!("\x1b[38;5;{value}m{symbols}\x1b[39m");

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations[0],
        format!(
            "newline:凡例: {} 利用不可  {} 経過済み  {} 繰返  {} 単発  {} 余差  {} 空き  {} 超過  (1文字=15分)",
            color(110, "#"),
            color(244, "x"),
            color(33, "="),
            color(208, "-"),
            color(28, ":"),
            color(34, "."),
            color(196, ">"),
        )
    );
    assert_eq!(
        writer.operations[2],
        format!(
            "newline:2026-08-24(月) {} {} [{}{}{}]{}",
            color(34, "-07:08"),
            color(196, "+46:09"),
            color(110, &"#".repeat(30)),
            color(244, &"x".repeat(53)),
            color(33, &"=".repeat(13)),
            color(196, &">".repeat(22)),
        )
    );
    assert_eq!(
        writer.operations[4],
        format!(
            "newline:2026-08-23(日) {} {} [{}{}{}{}{}{}]",
            color(196, "+01:02"),
            color(34, "-03:04"),
            color(110, "#"),
            color(244, "xx"),
            color(33, "==="),
            color(208, "----"),
            color(28, ":::::"),
            color(34, &".".repeat(81)),
        )
    );
}

#[test]
fn band_displayはterminalで余差累のzeroだけを黒色にする() {
    let mut row = BandDayRow {
        date: NaiveDate::from_ymd_opt(2026, 8, 25).unwrap(),
        accumulated_rho_diff_seconds: 0,
        accumulated_free_diff_seconds: 0,
        durations: BandDurations {
            unavailable_seconds: 0,
            elapsed_seconds: 0,
            repetitive_seconds: 0,
            non_repetitive_seconds: 0,
            rho_leeway_seconds: 0,
        },
    };

    let formatted = format_band_day_row(&row, true);

    assert!(formatted
        .starts_with("2026-08-25(火) \x1b[38;5;0m+00:00\x1b[39m \x1b[38;5;34m+00:00\x1b[39m ["));
    for (seconds, color, formatted_value) in [(-1, 34, "-00:00"), (1, 196, "+00:00")] {
        row.accumulated_rho_diff_seconds = seconds;
        let formatted = format_band_day_row(&row, true);
        assert!(formatted.contains(&format!("\x1b[38;5;{color}m{formatted_value}\x1b[39m")));
    }
    row.accumulated_rho_diff_seconds = 0;
    let plain = format_band_day_row(&row, false);
    assert!(plain.starts_with("2026-08-25(火) +00:00 +00:00 ["));
    assert!(!plain.contains('\x1b'));
}

#[test]
fn band_displayは日別rowが空でもlegendとsummaryとhealthy_alertを描画する() {
    let mut band = band_display_fixture();
    band.rows.clear();
    let display = DisplayModel::Band(band);
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations,
        [
            "newline:凡例: # 利用不可  x 経過済み  = 繰返  - 単発  : 余差  . 空き  > 超過  (1文字=15分)",
            "newline:",
            "newline:",
            "newline:今のタスクが片付く日付: 2日後の2026-08-25",
            "newline:最大の累積時間:  02時間05分 (2026-08-24), 最大のrhoの差: 1.25 (2026-08-24), 次にタスクを積める日付: 3日後の2026-08-26 (-1時間30分)",
            "newline:",
            "newline:[Info] 順調です。突発タスクに対応したり1日の終わり際にタスクを新しく積んだりする余裕があります。ひとまずは脇道に逸れずに予定の遂行をしてください。",
            "newline:",
        ]
    );
}

#[test]
fn pack_displayはtyped_row順と集計と空結果と親保留を描画する() {
    let first = NaiveDate::from_ymd_opt(2026, 8, 23).unwrap();
    let last = first.succ_opt().unwrap();
    let until = first
        .and_hms_opt(6, 0, 0)
        .unwrap()
        .and_local_timezone(chrono::Local)
        .unwrap();
    let packed = DisplayModel::Pack(PackDisplay {
        rows: vec![
            PackRow {
                parent: Some((until, Uuid::nil(), "後続".into())),
                source_date: NaiveDate::from_ymd_opt(2026, 8, 25).unwrap(),
                target_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
                work_seconds: 3_661,
                priority: 9,
                task_id: Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap(),
                name: "最初の前倒し".to_string(),
            },
            PackRow {
                parent: None,
                source_date: NaiveDate::from_ymd_opt(2026, 8, 26).unwrap(),
                target_date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
                work_seconds: 59,
                priority: -2,
                task_id: Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap(),
                name: "次の前倒し".to_string(),
            },
        ],
        first,
        last,
        preview: true,
        loads: vec![(first, Some(-3600), Some(-60)), (last, None, Some(0))],
    });
    let mut packed_writer = TraceWriter::default();

    render_display_model(&mut packed_writer, &packed).unwrap();

    assert_eq!(
        packed_writer.operations,
        [
            "newline:[試算] 2026-08-23 〜 2026-08-24",
            "newline:詰\t2026-08-25\t2026-08-23\t01:01\t優先度9\t11111111-1111-1111-1111-111111111111\t最初の前倒し",
            "newline:親保留\t2026-08-23 06:00\t00000000-0000-0000-0000-000000000000\t後続",
            "newline:詰\t2026-08-26\t2026-08-24\t00:00\t優先度-2\t22222222-2222-2222-2222-222222222222\t次の前倒し",
            "newline:余差累",
            "newline:2026-08-23\t-01:00 → -00:01",
            "newline:2026-08-24\t予定なし → +00:00",
            "newline:詰: 2件 01:02",
            "newline:[試算] 保存していません。",
        ]
    );

    let mut empty_writer = TraceWriter::default();
    render_display_model(
        &mut empty_writer,
        &DisplayModel::Pack(PackDisplay {
            rows: vec![],
            first,
            last,
            preview: false,
            loads: vec![],
        }),
    )
    .unwrap();
    assert_eq!(
        empty_writer.operations,
        [
            "newline:[反映] 2026-08-23 〜 2026-08-24",
            "newline:[Info] 詰められるタスクはありません。",
            "newline:余差累",
            "newline:詰: 0件 00:00"
        ]
    );
}

#[test]
fn flatten_displayはtyped移動rowと超過warningと未解消理由を既存順で描画する() {
    let first_task_id = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
    let second_task_id = Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap();
    let representative_id = Uuid::parse_str("aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa").unwrap();
    let rows = vec![
        FlattenRow {
            source_date: NaiveDate::from_ymd_opt(2026, 8, 25).unwrap(),
            target_date: NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
            work_seconds: 3_661,
            priority: 9,
            task_id: first_task_id,
            name: "最初の平準化".to_string(),
        },
        FlattenRow {
            source_date: NaiveDate::from_ymd_opt(2026, 8, 26).unwrap(),
            target_date: NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
            work_seconds: 59,
            priority: -2,
            task_id: second_task_id,
            name: "次の平準化".to_string(),
        },
    ];
    let display = DisplayModel::Flatten(FlattenDisplay {
        rows: rows.clone(),
        overflowed_task_count: 2,
        overflowed_work_seconds: 3_661,
        had_overload: true,
        unresolved_days: vec![
            FlattenUnresolvedDay {
                date: NaiveDate::from_ymd_opt(2026, 8, 27).unwrap(),
                excess_work_seconds: 1,
                reasons: vec![
                    FlattenReasonSummary {
                        reason: FlattenReason::OnOtherSide,
                        task_count: 1,
                        representative_task_id: Some(representative_id),
                        representative_task_name: Some("代表task".to_string()),
                    },
                    FlattenReasonSummary {
                        reason: FlattenReason::CrossesLogicalDate,
                        task_count: 2,
                        representative_task_id: Some(representative_id),
                        representative_task_name: None,
                    },
                    FlattenReasonSummary {
                        reason: FlattenReason::ExceedsDailyCapacity,
                        task_count: 3,
                        representative_task_id: None,
                        representative_task_name: Some("名前だけ".to_string()),
                    },
                    FlattenReasonSummary {
                        reason: FlattenReason::OwnDeadline,
                        task_count: 4,
                        representative_task_id: None,
                        representative_task_name: None,
                    },
                    FlattenReasonSummary {
                        reason: FlattenReason::RelatedDeadline,
                        task_count: 5,
                        representative_task_id: None,
                        representative_task_name: None,
                    },
                    FlattenReasonSummary {
                        reason: FlattenReason::Other,
                        task_count: 6,
                        representative_task_id: None,
                        representative_task_name: None,
                    },
                ],
            },
            FlattenUnresolvedDay {
                date: NaiveDate::from_ymd_opt(2026, 8, 28).unwrap(),
                excess_work_seconds: 3_599,
                reasons: vec![FlattenReasonSummary {
                    reason: FlattenReason::Other,
                    task_count: 7,
                    representative_task_id: None,
                    representative_task_name: None,
                }],
            },
        ],
    });
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations,
        [
            "newline:平\t2026-08-25\t2026-08-23\t01:01\t優先度9\t11111111-1111-1111-1111-111111111111\t最初の平準化",
            "newline:平\t2026-08-26\t2026-08-24\t00:00\t優先度-2\t22222222-2222-2222-2222-222222222222\t次の平準化",
            "newline:平: 2件 01:02 (未解消2日)",
            "newline:[Warn] 35日後の退避先は日次容量の上限を適用していません: 2件 01:01",
            "newline:[Warn] 平\t2026-08-27\t未解消 00:01",
            "newline:  相手待ち: 1件",
            "newline:    aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa\t代表task",
            "newline:  論理日境界をまたぐ: 2件",
            "newline:  1日の最大容量を超える: 3件",
            "newline:  自身の期限により翌日の開始時刻を維持できない: 4件",
            "newline:  仮延期によって関連taskの期限を超える: 5件",
            "newline:  その他: 6件",
            "newline:[Warn] 平\t2026-08-28\t未解消 01:00",
            "newline:  その他: 7件",
        ]
    );

    let mut no_overload_writer = TraceWriter::default();
    render_display_model(
        &mut no_overload_writer,
        &DisplayModel::Flatten(FlattenDisplay {
            rows: vec![],
            overflowed_task_count: 0,
            overflowed_work_seconds: 0,
            had_overload: false,
            unresolved_days: vec![],
        }),
    )
    .unwrap();
    assert_eq!(
        no_overload_writer.operations,
        ["newline:[Info] 100%を超過している日はありません。"]
    );
}

#[test]
fn focus_displayはtyped属性からancestorと残り時間とprogress境界を描画する() {
    let focus_started_at = Local.with_ymd_and_hms(2026, 7, 25, 12, 0, 0).unwrap();
    let task_id = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
    let mut task_attr = TaskAttr::with_identity("フォーカス対象", task_id, focus_started_at);
    task_attr.set_estimated_work_seconds(60 * 60);
    task_attr.set_actual_work_seconds(10 * 60);
    let task_debug = format!("Ok({task_attr:?})");
    let display = DisplayModel::Sequence(vec![
        DisplayModel::Tree(TreeDisplay::Ancestors {
            rows: vec![AncestorTreeRow {
                level: 0,
                task_id,
                first_available_date: NaiveDate::from_ymd_opt(2026, 7, 25).unwrap(),
                estimated_minutes: 60,
                name: "フォーカス対象".to_string(),
            }],
        }),
        DisplayModel::Focus(FocusDisplay::Header {
            project_category: Some(ProjectCategory::Investment),
            project_priority: 13,
            task_attr: Ok(Box::new(task_attr)),
        }),
        DisplayModel::Focus(FocusDisplay::Timing {
            estimated_work_seconds: 60 * 60,
            actual_work_seconds: 10 * 60,
            focus_started_at,
            now: Local.with_ymd_and_hms(2026, 7, 25, 12, 19, 0).unwrap(),
        }),
    ]);
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(
        writer.operations,
        [
            "raw:\n".to_string(),
            "newline:11111111-1111-1111-1111-111111111111 [2026/07/25] 60m フォーカス対象"
                .to_string(),
            "newline:".to_string(),
            "newline:focused task is: project_category=資 project_priority=13".to_string(),
            format!("newline:{task_debug}"),
            "newline:31 minutes left (since 12:00:00 until 12:50:00) focusing for 20 minutes"
                .to_string(),
            format!("newline:[{}{}] 48%", "█".repeat(48), "░".repeat(52)),
        ]
    );

    for (estimated_work_seconds, actual_work_seconds, now, expected_summary, expected_progress) in [
        (
            60,
            0,
            Local.with_ymd_and_hms(2026, 7, 25, 12, 0, 30).unwrap(),
            "30 seconds left (since 12:00:00 until 12:01:00) focusing for 1 minutes".to_string(),
            format!("[{}{}] 50%", "█".repeat(50), "░".repeat(50)),
        ),
        (
            60,
            0,
            Local.with_ymd_and_hms(2026, 7, 25, 12, 1, 1).unwrap(),
            "1 minutes over (since 12:00:00 until 12:01:00) focusing for 2 minutes".to_string(),
            format!("[{}]> 101%", "█".repeat(100)),
        ),
        (
            0,
            10 * 60,
            Local.with_ymd_and_hms(2026, 7, 25, 12, 19, 0).unwrap(),
            "30 minutes over (since 12:00:00 until 11:50:00) focusing for 20 minutes".to_string(),
            format!("[{}] --%", "-".repeat(100)),
        ),
        (
            i64::MAX,
            i64::MAX,
            Local.with_ymd_and_hms(2026, 7, 25, 12, 0, 1).unwrap(),
            "1 minutes over (since 12:00:00 until 12:00:00) focusing for 1 minutes".to_string(),
            format!("[{}] 100%", "█".repeat(100)),
        ),
        (
            100,
            -10,
            Local.with_ymd_and_hms(2026, 7, 25, 12, 0, 1).unwrap(),
            "1 minutes left (since 12:00:00 until 12:01:50) focusing for 1 minutes".to_string(),
            format!("[{}] 0%", "░".repeat(100)),
        ),
    ] {
        let mut task_attr =
            TaskAttr::with_identity("境界対象", Uuid::from_u128(2), focus_started_at);
        task_attr.set_estimated_work_seconds(estimated_work_seconds);
        task_attr.set_actual_work_seconds(actual_work_seconds);
        let expected_debug = format!("newline:Ok({task_attr:?})");
        let mut case_writer = TraceWriter::default();
        render_display_model(
            &mut case_writer,
            &DisplayModel::Sequence(vec![
                DisplayModel::Tree(TreeDisplay::Ancestors { rows: vec![] }),
                DisplayModel::Focus(FocusDisplay::Header {
                    project_category: None,
                    project_priority: 0,
                    task_attr: Ok(Box::new(task_attr)),
                }),
                DisplayModel::Focus(FocusDisplay::Timing {
                    estimated_work_seconds,
                    actual_work_seconds,
                    focus_started_at,
                    now,
                }),
            ]),
        )
        .unwrap();
        assert_eq!(
            case_writer.operations,
            [
                "raw:\n".to_string(),
                "newline:".to_string(),
                "newline:focused task is: project_category=_ project_priority=0".to_string(),
                expected_debug,
                format!("newline:{expected_summary}"),
                format!("newline:{expected_progress}"),
            ]
        );
    }
}

struct AlwaysFailWriter;

impl Write for AlwaysFailWriter {
    fn write(&mut self, _buffer: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "first write failure",
        ))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("later flush failure"))
    }
}

impl SchronuWriter for AlwaysFailWriter {
    fn writeln_newline(&mut self, _message: &str) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "later newline failure",
        ))
    }
}

#[test]
fn error_capturing_writerは最初のio_errorを保持して後続fragmentを処理する() {
    let mut inner = AlwaysFailWriter;
    let mut writer = ErrorCapturingWriter::new(&mut inner);
    writer.write_all(b"raw").unwrap();
    writer.writeln_newline("line").unwrap();
    writer.flush().unwrap();

    let error = writer.take_error().unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    assert!(writer.take_error().is_none());
}

#[test]
fn command_errorはdisplay_modelを経由してrendererへ渡される() {
    let error = std::io::Error::other("command failed");
    let display = DisplayModel::Message {
        level: MessageLevel::Error,
        text: error.to_string(),
    };
    let mut writer = TraceWriter::default();

    render_display_model(&mut writer, &display).unwrap();

    assert_eq!(writer.operations, ["newline:[Error] command failed"]);

    let mut broken_writer = AlwaysFailWriter;
    let error = render_display_model(&mut broken_writer, &display).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(error.to_string(), "later newline failure");
}
