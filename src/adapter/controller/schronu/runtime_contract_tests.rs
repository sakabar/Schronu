fn non_interactive_test_tokens(command: &str) -> Vec<String> {
    command.split_whitespace().map(str::to_string).collect()
}

fn execute_non_interactive_command_for_test(
    task_repository: &mut dyn TaskRepositoryTrait,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    command: &str,
) -> Result<(), RunError> {
    execute_non_interactive_command(
        task_repository,
        free_time_manager,
        &non_interactive_test_tokens(command),
    )
}

fn execute_non_interactive_command_at_for_test(
    task_repository: &mut dyn TaskRepositoryTrait,
    free_time_manager: &mut dyn FreeTimeManagerTrait,
    command: &str,
    operation_now: DateTime<Local>,
) -> Result<(), RunError> {
    execute_non_interactive_command_at(
        task_repository,
        free_time_manager,
        &non_interactive_test_tokens(command),
        operation_now,
    )
}

#[test]
fn test_resolve_upcoming_mmdd_未来の日付は現在年を使う() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let target_date = Local.with_ymd_and_hms(2026, 9, 26, 12, 0, 0).unwrap();
    let expected = try_next_logical_date_start(target_date).unwrap() - Duration::days(1);

    assert_eq!(resolve_upcoming_mmdd("9/26", now), Ok(Some(expected)));
}

#[test]
fn test_resolve_upcoming_mmdd_過去の日付は翌年を使う() {
    let now = Local.with_ymd_and_hms(2026, 10, 1, 12, 0, 0).unwrap();
    let target_date = Local.with_ymd_and_hms(2027, 9, 26, 12, 0, 0).unwrap();
    let expected = try_next_logical_date_start(target_date).unwrap() - Duration::days(1);

    assert_eq!(resolve_upcoming_mmdd("09/26", now), Ok(Some(expected)));
}

#[test]
fn test_resolve_upcoming_mmdd_当日の境界時刻は現在年を使う() {
    let target_date = Local.with_ymd_and_hms(2026, 9, 26, 12, 0, 0).unwrap();
    let now = try_next_logical_date_start(target_date).unwrap() - Duration::days(1);

    assert_eq!(resolve_upcoming_mmdd("9/26", now), Ok(Some(now)));
}

#[test]
fn test_resolve_upcoming_clear_or_gather_day_明は次の論理日を返す() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();

    assert_eq!(
        resolve_upcoming_clear_or_gather_day("明", now),
        Ok(Some(Local.with_ymd_and_hms(2026, 8, 15, 6, 0, 0).unwrap()))
    );
}

#[test]
fn test_resolve_upcoming_clear_or_gather_day_曜日は明日以降で最も近い日を返す() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();

    for (weekday, day) in [
        ("月", 17),
        ("火", 18),
        ("水", 19),
        ("木", 20),
        ("金", 21),
        ("土", 15),
        ("日", 16),
    ] {
        assert_eq!(
            resolve_upcoming_clear_or_gather_day(weekday, now),
            Ok(Some(Local.with_ymd_and_hms(2026, 8, day, 6, 0, 0).unwrap()))
        );
    }
}

#[test]
fn test_resolve_upcoming_clear_or_gather_day_午前6時前の明と不正値を扱う() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 2, 0, 0).unwrap();

    assert_eq!(
        resolve_upcoming_clear_or_gather_day("明", now),
        Ok(Some(Local.with_ymd_and_hms(2026, 8, 14, 6, 0, 0).unwrap()))
    );
    assert_eq!(resolve_upcoming_clear_or_gather_day("翌", now), Ok(None));
}

#[test]
fn test_resolve_upcoming_clear_or_gather_day_論理日計算不能を情報付きerrorにする() {
    let now = maximum_local_datetime();

    assert_eq!(
        resolve_upcoming_clear_or_gather_day("明", now),
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "next_logical_date_start",
            datetime: now,
        })
    );
}

#[test]
fn test_resolve_upcoming_clear_or_gather_day_曜日範囲外は曜日計算errorにする() {
    let now = maximum_local_datetime();

    assert_eq!(
        resolve_upcoming_clear_or_gather_day("月", now),
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "weekday_date",
            datetime: now,
        })
    );
}

#[test]
fn test_resolve_upcoming_clear_or_gather_day_mmddの翌年計算不能を情報付きerrorにする() {
    let now = maximum_local_datetime();

    assert_eq!(
        resolve_upcoming_clear_or_gather_day("12/31", now),
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "upcoming_calendar_date",
            datetime: now,
        })
    );
}

#[test]
fn test_resolve_show_all_pattern_年なし日付を完全日付へ変換する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    assert_eq!(
        resolve_show_all_pattern("9/26", now),
        Ok("2026/09/26".to_string())
    );
}

#[test]
fn test_resolve_show_all_pattern_過ぎた日付は翌年へ変換する() {
    let now = Local.with_ymd_and_hms(2026, 10, 1, 12, 0, 0).unwrap();

    assert_eq!(
        resolve_show_all_pattern("9/26", now),
        Ok("2027/09/26".to_string())
    );
}

#[test]
fn test_resolve_show_all_pattern_完全日付と検索語は変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    assert_eq!(
        resolve_show_all_pattern("2026/09/26", now),
        Ok("2026/09/26".to_string())
    );
    assert_eq!(
        resolve_show_all_pattern("タスク", now),
        Ok("タスク".to_string())
    );
}

#[test]
fn test_show_task_list_mmddの日時errorを伝搬して成功表示を返さず状態を変更しない() {
    let now = maximum_local_datetime();
    let task = new_test_task_handle("show all日時範囲外対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut next_id = || Uuid::nil();
    let mut task_factory = TaskFactory::new(now, &mut next_id);
    let mut context = RuntimeTaskTreeCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut free_time_manager,
        focused_task_id_opt: &mut focused_task_id_opt,
        task_factory: &mut task_factory,
        config: active_config(),
    };

    let actual = context.show_task_list(
        Some("12/31"),
        TaskListOrder::ScheduledStartDesc,
        true,
    );

    assert!(matches!(
        actual,
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "upcoming_calendar_date",
            datetime,
        }) if datetime == now
    ));
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
}

#[test]
fn test_show_task_listの不正な完全日付をerrorにして成功表示を返さず状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("show all不正日付対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut next_id = || Uuid::nil();
    let mut task_factory = TaskFactory::new(now, &mut next_id);
    let mut context = RuntimeTaskTreeCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut free_time_manager,
        focused_task_id_opt: &mut focused_task_id_opt,
        task_factory: &mut task_factory,
        config: active_config(),
    };

    let actual = context.show_task_list(
        Some("2026/02/30"),
        TaskListOrder::ScheduledStartDesc,
        true,
    );

    assert_eq!(
        actual,
        Err(ApplicationError::InvalidInput {
            field: "pattern",
            reason: "invalid calendar date",
        })
    );
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
}

#[test]
fn task_tree製品context_children複数はtyped_treeを返してfocusを維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();
    let root = new_test_task_handle("children root").unwrap();
    root.create_as_last_child(new_test_task_attr("first child"));
    root.create_as_last_child(new_test_task_attr("second child"));
    let root_id = root.get_id().unwrap();
    let snapshot = root.snapshot().unwrap();
    let (actual, resulting_root, focused_task_id_opt, _identity_count) =
        run_with_runtime_task_tree_context(root, now, Some(root_id), Uuid::from_u128(9001), |context| {
            context.focus_children()
        });
    let display = actual.unwrap();

    assert!(matches!(display, Some(DisplayModel::Tree(_))));
    assert_eq!(focused_task_id_opt, Some(root_id));
    assert_eq!(resulting_root.snapshot().unwrap(), snapshot);
}

#[test]
fn task_tree製品context_deepest分岐はtyped_treeを返して分岐taskへfocusする() {
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();
    let root = new_test_task_handle("deepest root").unwrap();
    let branch = root.create_as_last_child(new_test_task_attr("branch"));
    branch.create_as_last_child(new_test_task_attr("first leaf"));
    branch.create_as_last_child(new_test_task_attr("second leaf"));
    let root_id = root.get_id().unwrap();
    let branch_id = branch.get_id().unwrap();
    let snapshot = root.snapshot().unwrap();
    let (actual, resulting_root, focused_task_id_opt, _identity_count) =
        run_with_runtime_task_tree_context(root, now, Some(root_id), Uuid::from_u128(9002), |context| {
            context.focus_deepest()
        });
    let display = actual.unwrap();

    assert!(matches!(display, Some(DisplayModel::Tree(_))));
    assert_eq!(focused_task_id_opt, Some(branch_id));
    assert_eq!(resulting_root.snapshot().unwrap(), snapshot);
}

fn run_with_runtime_task_tree_context<T>(
    root: TaskHandle,
    now: DateTime<Local>,
    focused_task_id_opt: Option<Uuid>,
    generated_id: Uuid,
    operation: impl FnOnce(&mut RuntimeTaskTreeCommandContext<'_, '_, '_>) -> T,
) -> (T, TaskHandle, Option<Uuid>, usize) {
    let mut repository = TestTaskRepository::new(root, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = focused_task_id_opt;
    let id_generator_call_count = Cell::new(0);
    let mut next_id = || {
        id_generator_call_count.set(id_generator_call_count.get() + 1);
        generated_id
    };
    let mut task_factory = TaskFactory::new(now, &mut next_id);
    let actual = {
        let mut context = RuntimeTaskTreeCommandContext {
            task_repository: &mut repository,
            free_time_manager: &mut free_time_manager,
            focused_task_id_opt: &mut focused_task_id_opt,
            task_factory: &mut task_factory,
            config: active_config(),
        };
        operation(&mut context)
    };

    (
        actual,
        repository.task,
        focused_task_id_opt,
        id_generator_call_count.get(),
    )
}

#[test]
fn task_tree製品context_childrenが0件なら表示とfocus変更がない() {
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();
    let root = new_test_task_handle("no children root").unwrap();
    let root_id = root.get_id().unwrap();
    let snapshot = root.snapshot().unwrap();

    let (actual, resulting_root, focused_task_id_opt, identity_count) =
        run_with_runtime_task_tree_context(root, now, Some(root_id), Uuid::from_u128(9100), |context| {
            context.focus_children()
        });

    assert_eq!(actual, Ok(None));
    assert_eq!(focused_task_id_opt, Some(root_id));
    assert_eq!(resulting_root.snapshot().unwrap(), snapshot);
    assert_eq!(identity_count, 0);
}

#[test]
fn task_tree製品context_childrenが1件なら表示せずchildへfocusする() {
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();
    let root = new_test_task_handle("one child root").unwrap();
    let child = root.create_as_last_child(new_test_task_attr("only child"));
    let root_id = root.get_id().unwrap();
    let child_id = child.get_id().unwrap();
    let snapshot = root.snapshot().unwrap();

    let (actual, resulting_root, focused_task_id_opt, identity_count) =
        run_with_runtime_task_tree_context(root, now, Some(root_id), Uuid::from_u128(9101), |context| {
            context.focus_children()
        });

    assert_eq!(actual, Ok(None));
    assert_eq!(focused_task_id_opt, Some(child_id));
    assert_eq!(resulting_root.snapshot().unwrap(), snapshot);
    assert_eq!(identity_count, 0);
}

#[test]
fn task_tree製品context_deepestがleafなら表示せずfocusを維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();
    let root = new_test_task_handle("leaf root").unwrap();
    let leaf = root.create_as_last_child(new_test_task_attr("focused leaf"));
    let leaf_id = leaf.get_id().unwrap();
    let snapshot = root.snapshot().unwrap();

    let (actual, resulting_root, focused_task_id_opt, identity_count) =
        run_with_runtime_task_tree_context(root, now, Some(leaf_id), Uuid::from_u128(9102), |context| {
            context.focus_deepest()
        });

    assert_eq!(actual, Ok(None));
    assert_eq!(focused_task_id_opt, Some(leaf_id));
    assert_eq!(resulting_root.snapshot().unwrap(), snapshot);
    assert_eq!(identity_count, 0);
}

#[test]
fn task_tree製品context_next_upはfocusなしなら表示も状態変更もない() {
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();
    let root = new_test_task_handle("unfocused root").unwrap();
    let snapshot = root.snapshot().unwrap();

    let (actual, resulting_root, focused_task_id_opt, identity_count) =
        run_with_runtime_task_tree_context(root, now, None, Uuid::from_u128(9103), |context| {
            context.next_up("new parent", Some(10))
        });

    assert!(matches!(actual, Ok(NextUpResult::NoDisplay)));
    assert_eq!(focused_task_id_opt, None);
    assert_eq!(resulting_root.snapshot().unwrap(), snapshot);
    assert_eq!(identity_count, 0);
}

#[test]
fn task_tree製品context_next_up成功は表示せずparentを作成してfocusする() {
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();
    let root = new_test_task_handle("next-up success root").unwrap();
    let focused = root.create_as_last_child(new_test_task_attr("focused child"));
    let focused_id = focused.get_id().unwrap();
    let new_parent_id = Uuid::from_u128(9104);

    let (actual, resulting_root, focused_task_id_opt, identity_count) =
        run_with_runtime_task_tree_context(root, now, Some(focused_id), new_parent_id, |context| {
            context.next_up("new parent", Some(10))
        });

    assert!(matches!(actual, Ok(NextUpResult::NoDisplay)));
    assert_eq!(focused_task_id_opt, Some(new_parent_id));
    assert_eq!(identity_count, 1);
    let children = resulting_root.get_children().unwrap();
    assert_eq!(children.len(), 1);
    let new_parent = &children[0];
    assert_eq!(new_parent.get_id().unwrap(), new_parent_id);
    assert_eq!(new_parent.get_name().unwrap(), "new parent");
    assert_eq!(
        new_parent.get_children().unwrap()[0].get_id().unwrap(),
        focused_id
    );
}

#[test]
fn task_tree製品context_next_up_errorはreported_errorを返して状態を維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();
    for (root_focused, name, expected_error) in [
        (
            false,
            "123",
            ApplicationError::InvalidInput {
                field: "name",
                reason: "must not be an integer-only name",
            },
        ),
        (
            true,
            "new parent",
            ApplicationError::TaskTree(TaskTreeError::RootOperation),
        ),
    ] {
        let root = new_test_task_handle("next-up root").unwrap();
        let focused = if root_focused {
            root.clone()
        } else {
            root.create_as_last_child(new_test_task_attr("focused child"))
        };
        let focused_id = focused.get_id().unwrap();
        let snapshot = root.snapshot().unwrap();
        let (actual, resulting_root, focused_task_id_opt, id_generator_call_count) =
            run_with_runtime_task_tree_context(
                root,
                now,
                Some(focused_id),
                Uuid::from_u128(9003),
                |context| context.next_up(name, Some(10)),
            );
        let NextUpResult::ReportedError(actual_error) = actual.unwrap() else {
            panic!("next-up validation/root failure must be reported by the handler");
        };
        assert_eq!(actual_error, expected_error);
        assert_eq!(focused_task_id_opt, Some(focused_id));
        assert_eq!(resulting_root.snapshot().unwrap(), snapshot);
        assert_eq!(id_generator_call_count, 0);
    }
}

#[test]
fn test_backward_width_正常系1() {
    let s = String::from("あ");
    let cursor_x = 1;
    let actual = backward_width(&s, cursor_x);
    let expected = 2;
    assert_eq!(actual, expected);
}

#[test]
fn test_backward_width_異常系1() {
    let s = String::from("");
    let cursor_x = 10;
    let actual = backward_width(&s, cursor_x);
    let expected = 0;
    assert_eq!(actual, expected);
}

#[test]
fn test_backward_width_異常系2() {
    let s = String::from("テスト");
    let cursor_x = 0;
    let actual = backward_width(&s, cursor_x);
    let expected = 0;
    assert_eq!(actual, expected);
}

#[test]
fn test_calculate_rho_metrics_単発作業量に端数が漏れないこと() {
    let actual = calculate_rho_metrics(61, 61, 120);

    assert_eq!(actual.non_repetitive_work_hours, 0.0);
    assert_eq!(actual.non_repetitive_rho, 0.0);
}

#[test]
fn test_calculate_rho_metrics_混在ケースでも整合すること() {
    let actual = calculate_rho_metrics(5400, 1800, 120);

    assert!((actual._total_work_hours - 1.5).abs() < 1e-9);
    assert!((actual.repetitive_work_hours - 0.5).abs() < 1e-9);
    assert!((actual.non_repetitive_work_hours - 1.0).abs() < 1e-9);
    assert!((actual._available_hours - 2.0).abs() < 1e-9);
    assert!((actual.free_hours - 0.5).abs() < 1e-9);
    assert!((actual.rho - 0.75).abs() < 1e-9);
    assert!((actual.non_repetitive_rho - (1.0 / 1.5)).abs() < 1e-9);
}

#[test]
fn 暦は対象の残量ゼロを容量不足より優先する() {
    let assert_ratios = |output: String, rep: &str, one: &str| {
        for (series, expected) in [("rep ρ", rep), ("one ρ", one)] {
            let value = format!(" = {expected:>4}, Lq");
            assert!(
                output.lines().any(|line| line.starts_with(series) && line.contains(&value)),
                "{series} {expected}: {output}"
            );
        }
    };
    let midnight = Local.with_ymd_and_hms(2026, 11, 9, 0, 0, 0).unwrap();
    let project = new_test_task_handle("反復設定").unwrap();
    project.set_estimated_work_seconds(0).unwrap();
    project.set_repetition_interval_days_opt(Some(7)).unwrap();
    let task = project.create_as_last_child(new_test_task_attr("反復作業"));
    task.set_start_time(midnight).unwrap();
    task.set_estimated_work_seconds(3741).unwrap();
    task.set_fixed_start(true).unwrap();

    let output = execute_calendar_command_for_test("暦", midnight, project, 30);
    assert_ratios(output, "2.08", "0.00");

    for (offset, seconds, expected) in [(1741, 0, "0.00"), (1800, 0, "0.00"), (1741, 1, "inf")] {
        let now = midnight + Duration::seconds(offset);
        let task = new_test_task_handle("単発作業").unwrap();
        task.set_start_time(now).unwrap();
        task.set_estimated_work_seconds(seconds).unwrap();
        let output = execute_calendar_command_for_test("暦", now, task, 0);
        assert_ratios(output, expected, expected);
    }
}

#[test]
fn test_calculate_lq_opt_負荷率が1以上ならinf扱いになること() {
    use schronu_shared::rho::calculate_lq_opt;
    assert_eq!(calculate_lq_opt(1.0), None);
    assert_eq!(calculate_lq_opt(f64::INFINITY), None);
}

#[test]
fn test_get_byte_offset_for_insert_正常系1() {
    // "|"
    let line = String::from("");
    let cursor_x: usize = 0;
    let actual = get_byte_offset_for_insert(&line, cursor_x);
    let expected = 0;
    assert_eq!(actual, expected);
}

#[test]
fn test_get_byte_offset_for_insert_正常系2() {
    // |例1の文字列
    let line = String::from("例1の文字列");
    let cursor_x: usize = 0;
    let actual = get_byte_offset_for_insert(&line, cursor_x);
    let expected = 0;
    assert_eq!(actual, expected);
}

#[test]
fn test_get_byte_offset_for_insert_正常系3() {
    // 例1の|文字列
    let line = String::from("例1の文字列");
    let cursor_x: usize = 3;
    let actual = get_byte_offset_for_insert(&line, cursor_x);
    let expected = String::from("例1の").len(); // 3+1+3=7
    assert_eq!(actual, expected);
}

#[test]
fn test_get_byte_offset_for_insert_正常系4() {
    // あ|
    let line = String::from("あ");
    let cursor_x: usize = 1;
    let actual = get_byte_offset_for_insert(&line, cursor_x);
    let expected = String::from("あ").len(); // 3
    assert_eq!(actual, expected);
}

#[test]
fn test_get_width_for_rerender_正常系_アスキー() {
    let header = String::from("schronu>");
    let line = String::from("project new");
    let cursor_x = 3;

    let actual = get_width_for_rerender(&header, &line, cursor_x);
    let expected = 11; // "schronu>pro"
    assert_eq!(actual, expected);
}

#[test]
fn test_get_width_for_rerender_正常系_多バイト1() {
    let header = String::from("schronu>");
    let line = String::from("breakdown タク1"); // 「ス」を入れたい
    let cursor_x = 11;

    let actual = get_width_for_rerender(&header, &line, cursor_x);
    let expected = 20; // "schronu>breakdown タ"
    assert_eq!(actual, expected);
}

#[test]
fn test_get_width_for_rerender_正常系_多バイト2() {
    let header = String::from("schronu>");
    let line = String::from("あい");
    let cursor_x = 2;

    let actual = get_width_for_rerender(&header, &line, cursor_x);
    let expected = 12; // "schronu>あい"
    assert_eq!(actual, expected);
}

#[test]
fn test_get_forward_width_正常系1() {
    let line = String::from("あ");
    let cursor_x = 0;

    let actual = get_forward_width(&line, cursor_x);
    let expected = 2;
    assert_eq!(actual, expected);
}

#[test]
fn test_extract_url_正常系() {
    let input = "これはhttps://example.com?param1=hoge&param2=barというURLです。";
    let actual = extract_url(input);
    let expected = Some(String::from("https://example.com?param1=hoge&param2=bar"));

    assert_eq!(actual, expected);
}

#[test]
#[allow(non_snake_case)]
fn test_extract_url_正常系_URLが2つ() {
    let input = "これはhttps://example.com?param1=hoge&param2=barとhttps://example.com";
    let actual = extract_url(input);
    let expected = Some(String::from("https://example.com?param1=hoge&param2=bar"));

    assert_eq!(actual, expected);
}

#[test]
#[allow(non_snake_case)]
fn test_extract_url_正常系_2つのURLがスペース区切り() {
    let input = "これはhttps://example.com?param1=hoge&param2=bar https://example.com";
    let actual = extract_url(input);
    let expected = Some(String::from("https://example.com?param1=hoge&param2=bar"));

    assert_eq!(actual, expected);
}

#[test]
#[allow(non_snake_case)]
fn test_extract_url_正常系_正しいURLのまま文字列が終わるケース() {
    let input = "正しいURLのまま文字列が終わるケースhttps://example.com/hoge";
    let actual = extract_url(input);
    let expected = Some(String::from("https://example.com/hoge"));

    assert_eq!(actual, expected);
}

#[test]
fn test_make_obsidian_search_url_task_idをqueryにする() {
    let query = "11111111-1111-1111-1111-111111111111";
    let actual = make_obsidian_search_url(query);
    let expected =
        "obsidian://search?vault=Obsidian-Work&query=11111111-1111-1111-1111-111111111111";

    assert_eq!(actual, expected);
}

#[test]
fn test_make_obsidian_search_url_vault名をpercent_encodeする() {
    let actual = make_obsidian_search_url_with_vault("task id", "Work & Personal");

    assert_eq!(
        actual,
        "obsidian://search?vault=Work%20%26%20Personal&query=task%20id"
    );
}

#[test]
fn test_make_obsidian_root_task_search_url_子タスクからrootのtask_idをqueryにする() {
    let mut root_task = new_test_task_handle("root").unwrap();
    let root_task_id = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
    let _ = root_task.set_id(root_task_id);
    let child_task = root_task.create_as_last_child(new_test_task_attr("child"));

    let actual = make_obsidian_root_task_search_url(&child_task);
    let expected =
        "obsidian://search?vault=Obsidian-Work&query=11111111-1111-1111-1111-111111111111";

    assert_eq!(actual, expected);
}

#[test]
fn obsidian検索はrootと孫でも同じuuidと設定vaultを使う() {
    let root = TaskHandle::with_identity(
        "root search contract",
        Uuid::from_u128(1),
        Local::now(),
    ).unwrap();
    let child = root.create_as_last_child(new_test_task_attr("child search contract"));
    let grandchild = child.create_as_last_child(new_test_task_attr("grandchild search contract"));
    for task in [&root, &child, &grandchild] {
        assert_eq!(
            make_obsidian_root_task_search_url_with_vault(task, "検証 & Work=Notes").unwrap(),
            "obsidian://search?vault=%E6%A4%9C%E8%A8%BC%20%26%20Work%3DNotes&query=00000000-0000-0000-0000-000000000001"
        );
    }
}

#[test]
fn test_split_amount_and_unit() {
    let input = "暦";
    let actual = super::cli_syntax::split_amount_and_unit(input);

    assert_eq!(actual, ("", "暦"));
}

#[test]
fn test_split_amount_and_unit_err() {
    let input = "6543abc123def456gh789";
    let actual = super::cli_syntax::split_amount_and_unit(input);

    assert_eq!(actual, ("6543", "abc123def456gh789"));
}

#[test]
fn test_decide_time_明_6時以降は次のschronu日付にする() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 15, 0).unwrap();
    let tokens = vec!["始", "7:00", "明"];

    let actual = decide_time(&tokens, &now);
    let expected = Some(Local.with_ymd_and_hms(2026, 5, 18, 7, 0, 0).unwrap());

    assert_eq!(actual, expected);
}

#[test]
fn test_decide_time_明_24時過ぎは直近6時を使う() {
    let now = Local.with_ymd_and_hms(2026, 5, 18, 0, 15, 0).unwrap();
    let tokens = vec!["始", "7:00", "明"];

    let actual = decide_time(&tokens, &now);
    let expected = Some(Local.with_ymd_and_hms(2026, 5, 18, 7, 0, 0).unwrap());

    assert_eq!(actual, expected);
}

#[test]
fn test_decide_finish_time_今は現在時刻を返す() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 15, 0).unwrap();
    let tokens = vec!["終", "今"];

    let actual = decide_finish_time(&tokens, &now);

    assert_eq!(actual, Some(now));
}

#[test]
fn test_decide_finish_time_時刻指定はdecide_timeと同じ形式で解釈する() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 15, 0).unwrap();
    let tokens = vec!["終", "7:00", "明"];

    let actual = decide_finish_time(&tokens, &now);
    let expected = Some(Local.with_ymd_and_hms(2026, 5, 18, 7, 0, 0).unwrap());

    assert_eq!(actual, expected);
}

#[test]
fn test_decide_finish_time_秒つき時刻を解釈する() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 15, 0).unwrap();
    let tokens = vec!["終", "9:23:45", "2026/7/4"];

    let actual = decide_finish_time(&tokens, &now);
    let expected = Some(Local.with_ymd_and_hms(2026, 7, 4, 9, 23, 45).unwrap());

    assert_eq!(actual, expected);
}

#[test]
fn test_decide_finish_time_不正な時刻は完了時刻にしない() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 15, 0).unwrap();
    let tokens = vec!["終", "xxx"];

    let actual = decide_finish_time(&tokens, &now);

    assert_eq!(actual, None);
}

#[test]
fn test_decide_finish_time_不正な秒は完了時刻にしない() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 15, 0).unwrap();
    let tokens = vec!["終", "9:23:60", "2026/7/4"];

    let actual = decide_finish_time(&tokens, &now);

    assert_eq!(actual, None);
}

#[test]
fn test_decide_finish_time_不正な日付は完了時刻にしない() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 15, 0).unwrap();
    let tokens = vec!["終", "14:30", "xxx"];

    let actual = decide_finish_time(&tokens, &now);

    assert_eq!(actual, None);
}

#[test]
fn test_report_command_resultはtask_tree_errorを既存の操作エラー形式で表示する() {
    let mut stdout = TestWriter::new();

    report_command_result(
        &mut stdout,
        Err(CommandError::Application(ApplicationError::TaskTree(
            TaskTreeError::Borrow,
        ))),
    );

    assert_eq!(
        stdout.into_string(),
        "[Error] 操作エラー: task tree operation failed: cannot borrow task tree data\n"
    );
}

#[test]
fn test_error_display_modelはcommand_errorをwriter固有newlineで表示する() {
    let error = CommandError::Application(ApplicationError::TaskTree(TaskTreeError::Borrow));
    let display = error_display_model(&error);
    let mut stdout = TestWriter::new_with_newline_prefix("<reset>");

    render_display_model(&mut stdout, &display).unwrap();

    assert_eq!(
        stdout.into_string(),
        "<reset>[Error] 操作エラー: task tree operation failed: cannot borrow task tree data\n"
    );

    let mut failing_stdout = FailingNewlineWriter::fail_once();
    let output_error = render_display_model(&mut failing_stdout, &display).unwrap_err();
    assert_eq!(output_error.kind(), std::io::ErrorKind::Other);
    assert_eq!(output_error.to_string(), "newline write failure");
}

#[test]
fn test_execute_空_日付指定は指定日の予定開始時刻でtodoをpendingにする() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let schronu_day_start = Local.with_ymd_and_hms(2026, 8, 15, 6, 0, 0).unwrap();
    let task = new_test_task_handle("日付指定の空対象").unwrap();
    let _ = task.set_start_time(schronu_day_start + Duration::hours(4));
    let _ = task.set_estimated_work_seconds(30 * 60);
    let task_id = task.get_id().unwrap();
    let original_start_time = task.get_start_time().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "空 13:00 8/15");

    assert_eq!(result.task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        result.task.get_pending_until().unwrap(),
        schronu_day_start + Duration::hours(7)
    );
    assert_eq!(result.task.get_start_time().unwrap(), original_start_time);
}

#[test]
fn test_execute_空_明指定は次の論理日の予定をpendingにする() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let schronu_day_start = Local.with_ymd_and_hms(2026, 8, 15, 6, 0, 0).unwrap();
    let task = new_test_task_handle("明指定の空対象").unwrap();
    let _ = task.set_start_time(schronu_day_start + Duration::hours(4));
    let _ = task.set_estimated_work_seconds(30 * 60);
    let task_id = task.get_id().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "空 13:00 明");

    assert_eq!(result.task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        result.task.get_pending_until().unwrap(),
        schronu_day_start + Duration::hours(7)
    );
}

#[test]
fn test_execute_空_日付selectorの論理日計算不能を情報付きerrorにして変更しない() {
    let now = maximum_local_datetime();
    let task = new_test_task_handle("日時範囲外の空対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let actual = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "空 13:00 明",
    );

    assert!(matches!(
        actual,
        Err(CommandError::Application(
            ApplicationError::LogicalDateOutOfRange {
                operation: "next_logical_date_start",
                datetime,
            }
        )) if datetime == now
    ));
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert!(stdout.into_string().is_empty());
}

#[test]
fn test_execute_空_mmddの翌年計算不能を情報付きerrorにして変更しない() {
    let now = maximum_local_datetime();
    let task = new_test_task_handle("日時範囲外のMMDD空対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let actual = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "空 13:00 12/31",
    );

    assert!(matches!(
        actual,
        Err(CommandError::Application(
            ApplicationError::LogicalDateOutOfRange {
                operation: "upcoming_calendar_date",
                datetime,
            }
        )) if datetime == now
    ));
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert!(stdout.into_string().is_empty());
}

#[test]
fn test_execute_集_日付指定はpendingを論理日開始へ集める() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let schronu_day_start = Local.with_ymd_and_hms(2026, 8, 15, 6, 0, 0).unwrap();
    let task = new_test_task_handle("日付指定の集対象").unwrap();
    let _ = task.set_start_time(schronu_day_start + Duration::hours(4));
    let _ = task.set_estimated_work_seconds(30 * 60);
    let _ = task.set_orig_status(Status::Pending);
    let _ = task.set_pending_until(schronu_day_start + Duration::hours(6));
    let task_id = task.get_id().unwrap();
    let original_start_time = task.get_start_time().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "集 13:00 8/15");

    assert_eq!(result.task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(result.task.get_pending_until().unwrap(), schronu_day_start);
    assert_eq!(result.task.get_start_time().unwrap(), original_start_time);
}

#[test]
fn test_execute_集_曜日指定は次に来る曜日の論理日開始へ集める() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let schronu_day_start = Local.with_ymd_and_hms(2026, 8, 17, 6, 0, 0).unwrap();
    let task = new_test_task_handle("曜日指定の集対象").unwrap();
    let _ = task.set_start_time(schronu_day_start + Duration::hours(4));
    let _ = task.set_estimated_work_seconds(30 * 60);
    let _ = task.set_orig_status(Status::Pending);
    let _ = task.set_pending_until(schronu_day_start + Duration::hours(6));
    let task_id = task.get_id().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "集 24:00 月");

    assert_eq!(result.task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(result.task.get_pending_until().unwrap(), schronu_day_start);
}

#[test]
fn test_execute_集_曜日selector範囲外を情報付きerrorにして変更しない() {
    let now = maximum_local_datetime();
    let task = new_test_task_handle("日時範囲外の曜日集約対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let actual = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "集 13:00 月",
    );

    assert!(matches!(
        actual,
        Err(CommandError::Application(
            ApplicationError::LogicalDateOutOfRange {
                operation: "weekday_date",
                datetime,
            }
        )) if datetime == now
    ));
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert!(stdout.into_string().is_empty());
}

#[test]
fn test_execute_空_日付指定はpending_untilの半開区間だけを変更する() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let schronu_day_start = Local.with_ymd_and_hms(2026, 8, 15, 6, 0, 0).unwrap();
    let task = new_test_task_handle("日付指定のpending対象").unwrap();
    let _ = task.set_start_time(schronu_day_start + Duration::hours(4));
    let _ = task.set_estimated_work_seconds(30 * 60);
    let _ = task.set_orig_status(Status::Pending);
    let _ = task.set_pending_until(schronu_day_start + Duration::hours(5));
    let task_id = task.get_id().unwrap();
    let original_start_time = task.get_start_time().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "clear 13:00 8/15");

    assert_eq!(result.task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        result.task.get_pending_until().unwrap(),
        schronu_day_start + Duration::hours(7)
    );
    assert_eq!(result.task.get_start_time().unwrap(), original_start_time);
}

#[test]
fn test_execute_空_日付指定は予定候補外のpendingを変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let schronu_day_start = Local.with_ymd_and_hms(2026, 8, 15, 6, 0, 0).unwrap();
    let task = new_test_task_handle("予定候補外のpending").unwrap();
    let _ = task.set_start_time(schronu_day_start + Duration::days(1));
    let _ = task.set_estimated_work_seconds(30 * 60);
    let _ = task.set_orig_status(Status::Pending);
    let original_pending_until = schronu_day_start + Duration::hours(5);
    let _ = task.set_pending_until(original_pending_until);
    let task_id = task.get_id().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "空 13:00 8/15");

    assert_eq!(result.task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        result.task.get_pending_until().unwrap(),
        original_pending_until
    );
}

#[test]
fn test_execute_日付指定の不正入力は状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let task = new_test_task_handle("不正入力対象").unwrap();
    let _ = task.set_start_time(now);
    let task_id = task.get_id().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "空 06:00 8/15");

    assert_eq!(result.task.get_orig_status().unwrap(), Status::Todo);
    assert_eq!(result.task.get_start_time().unwrap(), now);
}

#[test]
fn test_execute_約は繰り返し子と親をfixed_atomicにする() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let root = new_test_task_handle("通常祖先").unwrap();
    let repeating_parent = root
        .create_child(new_test_task_attr("繰り返し親"))
        .unwrap();
    repeating_parent
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let current = repeating_parent
        .create_child(new_test_task_attr("今回"))
        .unwrap();
    let current_id = current.get_id().unwrap();

    let result = execute_command_for_test(root, now, Some(current_id), "約 14:30 8/15");

    let actual_current = result.task.get_by_id(current_id).unwrap().unwrap();
    let actual_parent = actual_current.parent().unwrap().unwrap();
    assert!(actual_current.get_fixed_start().unwrap());
    assert!(actual_current.get_atomic().unwrap());
    assert!(actual_parent.get_fixed_start().unwrap());
    assert!(actual_parent.get_atomic().unwrap());
    assert!(!result.task.get_fixed_start().unwrap());
    assert!(!result.task.get_atomic().unwrap());
}

#[test]
fn test_execute_始と約の不正時刻はtask日時を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let original_start = Local.with_ymd_and_hms(2026, 8, 15, 8, 0, 0).unwrap();
    let original_deadline = Local.with_ymd_and_hms(2026, 8, 16, 18, 0, 0).unwrap();

    for command in ["始 invalid", "約 invalid"] {
        let task = new_test_task_handle("不正時刻対象").unwrap();
        let _ = task.set_start_time(original_start);
        let _ = task.set_deadline_time_opt(Some(original_deadline));
        task.set_fixed_start(true).unwrap();
        let task_id = task.get_id().unwrap();

        let result = execute_command_for_test(task, now, Some(task_id), command);

        assert_eq!(result.task.get_start_time().unwrap(), original_start);
        assert_eq!(
            result.task.get_deadline_time_opt().unwrap(),
            Some(original_deadline)
        );
        assert!(result.task.get_fixed_start().unwrap());
        assert!(!result.task.get_atomic().unwrap());
        assert_eq!(result.focused_task_id_opt, Some(task_id));
    }
}

#[test]
fn test_execute_空_2引数は従来通り現在時刻基準で処理する() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let task = new_test_task_handle("従来の空対象").unwrap();
    let _ = task.set_start_time(now);
    let task_id = task.get_id().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "空 120");

    assert_eq!(result.task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        result.task.get_pending_until().unwrap(),
        now + Duration::minutes(120)
    );
}

#[test]
fn test_execute_空と集_2引数の不正なcalendar時刻は変更せず拒否する() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();

    for command in ["空 13:99", "集 13:99"] {
        let task = new_test_task_handle("不正calendar時刻対象").unwrap();
        let task_id = task.get_id().unwrap();
        let original_snapshot = task.snapshot().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let mut stdout = TestWriter::new();

        let actual = execute(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            command,
        );

        assert!(actual.is_ok());
        assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
        assert_eq!(focused_task_id_opt, Some(task_id));
        assert!(stdout.into_string().is_empty());
    }
}

#[test]
fn test_execute_空と集_i64範囲外のminutesは変更せず拒否する() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();

    for command in ["空 9223372036854775808", "集 9223372036854775808"] {
        let task = new_test_task_handle("i64範囲外minutes対象").unwrap();
        let task_id = task.get_id().unwrap();
        let original_snapshot = task.snapshot().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let mut stdout = TestWriter::new();

        let actual = execute(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            command,
        );

        assert!(actual.is_ok());
        assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
        assert_eq!(focused_task_id_opt, Some(task_id));
        assert!(stdout.into_string().is_empty());
    }
}

#[test]
fn test_execute_空と集_minutesの日時範囲外を情報付きerrorにして変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();

    for command in ["空 9223372036854775807", "集 9223372036854775807"] {
        let task = new_test_task_handle("minutes日時範囲外対象").unwrap();
        let task_id = task.get_id().unwrap();
        let original_snapshot = task.snapshot().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let mut stdout = TestWriter::new();

        let actual = execute(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            command,
        );

        assert!(matches!(
            actual,
            Err(CommandError::Application(
                ApplicationError::LogicalDateOutOfRange {
                    operation: "clear_or_gather_minutes",
                    datetime,
                }
            )) if datetime == now
        ));
        assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
        assert_eq!(focused_task_id_opt, Some(task_id));
        assert!(stdout.into_string().is_empty());
    }
}

#[test]
fn test_execute_集_2引数は従来通りtodoへ戻す() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let task = new_test_task_handle("従来の集対象").unwrap();
    let _ = task.set_start_time(now);
    let _ = task.set_orig_status(Status::Pending);
    let _ = task.set_pending_until(now + Duration::minutes(60));
    let task_id = task.get_id().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "集 120");

    assert_eq!(result.task.get_orig_status().unwrap(), Status::Todo);
}

#[test]
fn test_execute_pack_前倒し内容と集計を表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("前倒し対象").unwrap();
    let _ = task.sync_clock(now);
    let _ = task.set_start_time(now);
    let _ = task.set_estimated_work_seconds(30 * 60);
    let _ = task.set_priority(9);
    let _ = task.set_pending_until(now + Duration::days(10));
    let _ = task.set_orig_status(Status::Pending);
    let task_id = task.get_id().unwrap();
    let repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::with_free_minutes(120);
    let mut stdout = TestWriter::new();

    execute_pack(&mut stdout, &repository, &mut free_time_manager);

    let output = stdout.into_string();
    assert!(output.contains(&format!(
        "詰\t2026-08-21\t2026-08-11\t00:30\t優先度9\t{}\t前倒し対象",
        task_id
    )));
    assert!(output.contains("詰: 1件 00:30 (スキップ0件)"));
}

#[test]
fn test_execute_pack_候補なしを表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("対象外").unwrap();
    let _ = task.sync_clock(now);
    let repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::with_free_minutes(120);
    let mut stdout = TestWriter::new();

    execute_pack(&mut stdout, &repository, &mut free_time_manager);

    assert_eq!(
        stdout.into_string(),
        "[Info] 詰められるタスクはありません。\n"
    );
}

#[test]
fn test_execute_pack_収まらない候補はスキップ件数だけを表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("大きい").unwrap();
    let _ = task.sync_clock(now);
    let _ = task.set_start_time(now);
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_priority(9);
    let _ = task.set_pending_until(now + Duration::days(10));
    let _ = task.set_orig_status(Status::Pending);
    let repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::with_free_minutes(60);
    let mut stdout = TestWriter::new();

    execute_pack(&mut stdout, &repository, &mut free_time_manager);

    let output = stdout.into_string();
    assert!(!output.contains("[Skip]"));
    assert!(!output.contains("大きい"));
    assert!(output.contains("詰: 0件 00:00 (スキップ1件)"));
}

#[test]
fn test_execute_詰とpackの両aliasで製品command経路を実行する() {
    for command in ["詰", "pack"] {
        let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
        let task = new_test_task_handle("対象").unwrap();
        let _ = task.sync_clock(now);
        let _ = task.set_start_time(now);
        let _ = task.set_estimated_work_seconds(30 * 60);
        let _ = task.set_pending_until(now + Duration::days(10));
        let _ = task.set_orig_status(Status::Pending);
        let mut repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::with_free_minutes(120);
        let mut stdout = TestWriter::new();
        let mut focused_task_id_opt = None;

        let _ = execute(
            &mut stdout,
            &mut repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            command,
        );

        assert!(stdout.into_string().contains("詰: 1件 00:30 (スキップ0件)"));
        assert!(repository.task.get_pending_until().unwrap() < now + Duration::days(10));
    }
}

#[test]
fn test_execute_表示コマンドはwriter固有の改行処理を保持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for command in ["今", "暦", "帯"] {
        let task = new_test_task_handle("改行処理確認用タスク").unwrap();
        let _ = task.set_estimated_work_seconds(60 * 60);
        let _ = task.set_start_time(now);
        let _ = task.set_pending_until(now);
        let _ = task.set_orig_status(Status::Pending);
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::with_free_minutes(10 * 60);
        let mut focused_task_id_opt = None;
        let mut stdout = TestWriter::new_with_newline_prefix("<reset>");

        execute(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            command,
        )
        .unwrap();

        let output = stdout.into_string();
        assert!(output.contains("<reset>"), "{command}: {output}");
        assert!(
            output
                .lines()
                .filter(|line| !line.is_empty())
                .all(|line| line.starts_with("<reset>")),
            "{command}: {output}"
        );
    }
}

#[test]
fn test_execute_改行出力の失敗を捕捉して後続出力を継続する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("出力失敗確認用タスク").unwrap();
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_start_time(now);
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = None;
    let mut stdout = FailingNewlineWriter::fail_once();

    let actual = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "今",
    );

    assert!(matches!(
        actual,
        Err(CommandError::Output(error)) if error.kind() == std::io::ErrorKind::Other
    ));
    assert!(stdout.newline_call_count > 1);
    let output = String::from_utf8(stdout.buffer).unwrap();
    assert!(output.contains("<reset>"), "{output}");
}

#[test]
fn task_tree表示commandは製品経路でtyped_fieldと表示modelを反映する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let root = new_test_task_handle("ROOT").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let mut matched_attr = new_test_task_attr("BOUNDARY_MATCH");
    matched_attr.set_estimated_work_seconds(15 * 60);
    matched_attr.set_start_time(now);
    let matched = root.create_as_last_child(matched_attr);
    let _ = matched.sync_clock(now);
    let mut other_attr = new_test_task_attr("BOUNDARY_OTHER");
    other_attr.set_estimated_work_seconds(15 * 60);
    other_attr.set_start_time(now);
    let other = root.create_as_last_child(other_attr);
    let _ = other.sync_clock(now);
    let root_id = root.get_id().unwrap();
    let matched_id = matched.get_id().unwrap();
    let other_id = other.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(root, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(root_id);

    let mut show_all_output = TestWriter::new();
    execute(
        &mut show_all_output,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "全 BOUNDARY_MATCH",
    )
    .unwrap();
    let show_all_output = show_all_output.into_string();
    assert!(show_all_output.contains("BOUNDARY_MATCH"));
    assert!(!show_all_output.contains("BOUNDARY_OTHER"));

    focused_task_id_opt = Some(root_id);
    let mut tree_output = TestWriter::new();
    execute(
        &mut tree_output,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "樹",
    )
    .unwrap();
    let tree_output = tree_output.into_string();
    assert!(tree_output.contains("BOUNDARY_MATCH"), "{tree_output}");
    assert!(tree_output.contains("BOUNDARY_OTHER"), "{tree_output}");

    let mut list_output = TestWriter::new();
    execute(
        &mut list_output,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "今",
    )
    .unwrap();
    assert!(list_output.into_string().contains("BOUNDARY_MATCH"));

    let mut focus_output = TestWriter::new();
    execute(
        &mut focus_output,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &format!("見 {matched_id}"),
    )
    .unwrap();
    assert_eq!(focused_task_id_opt, Some(matched_id));

    other.set_orig_status(Status::Pending).unwrap();
    let mut pick_output = TestWriter::new();
    execute(
        &mut pick_output,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &format!("選 {other_id}"),
    )
    .unwrap();
    assert_eq!(focused_task_id_opt, Some(other_id));
    assert_eq!(other.get_orig_status().unwrap(), Status::Todo);
}

#[test]
fn calendarとbandは製品経路で代表出力とansi_capabilityを維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let make_task = || {
        let task = new_test_task_handle("BOUNDARY_DAILY").unwrap();
        let _ = task.set_estimated_work_seconds(60 * 60);
        let _ = task.set_start_time(now);
        let _ = task.set_pending_until(now);
        let _ = task.set_orig_status(Status::Pending);
        task
    };

    let calendar = execute_calendar_command_for_test("暦", now, make_task(), 10 * 60);
    assert!(calendar.contains("2026-08-11(火)"));
    assert!(calendar.contains("日          \t空"));

    let band =
        execute_calendar_command_with_ansi_color_for_test(
            "帯",
            now,
            make_task(),
            Some(10 * 60),
            true,
        );
    assert!(band.contains("凡例:"));
    assert!(band.contains("\x1b[38;5;"));

    let pipe_band =
        execute_calendar_command_with_ansi_color_for_test(
            "帯",
            now,
            make_task(),
            Some(10 * 60),
            false,
        );
    assert!(pipe_band.contains("凡例:"));
    assert!(!pipe_band.contains("\x1b["));
}

#[test]
fn routine_loadは製品経路で共通集計を表示する() {
    let now = Local.with_ymd_and_hms(2026, 10, 3, 12, 0, 0).unwrap();
    let routine = new_test_task_handle("日次レビュー").unwrap();
    routine.set_repetition_interval_days_opt(Some(1)).unwrap();
    let occurrence = routine.create_as_last_child(new_test_task_attr("今日のレビュー"));
    occurrence.set_estimated_work_seconds(30 * 60).unwrap();
    occurrence.set_start_time(now).unwrap();

    let actual = execute_calendar_command_for_test("荷", now, routine, 10 * 60);

    assert!(actual.contains("今日から27日後までの繰返負荷"), "{actual}");
    assert!(
        actual.contains("間隔")
            && actual.find("間隔").unwrap() < actual.find("プロジェクト / 繰返").unwrap(),
        "{actual}"
    );
    assert!(
        actual.contains("1日     00:30       1日    00:30  日次レビュー / 日次レビュー"),
        "{actual}"
    );
}

#[test]
fn test_execute_選は余分なargumentを無視して先頭taskをtodoに戻す() {
    let now = Local.with_ymd_and_hms(2026, 8, 28, 12, 0, 0).unwrap();
    let task = new_test_task_handle("選択対象").unwrap();
    task.set_orig_status(Status::Pending).unwrap();
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = None;
    let mut stdout = TestWriter::new();

    execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &format!("選 {task_id} ignored invalid"),
    )
    .unwrap();

    assert_eq!(focused_task_id_opt, Some(task_id));
    assert_eq!(task.get_orig_status().unwrap(), Status::Todo);
}

#[test]
fn test_execute_選_task_id省略時はfocus中taskをtodoに戻す() {
    let now = Local.with_ymd_and_hms(2026, 8, 28, 12, 0, 0).unwrap();
    let task = new_test_task_handle("focus対象").unwrap();
    task.set_orig_status(Status::Pending).unwrap();
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "選",
    )
    .unwrap();

    assert_eq!(focused_task_id_opt, Some(task_id));
    assert_eq!(task.get_orig_status().unwrap(), Status::Todo);
}

#[test]
fn test_execute_選_task_id省略時にfocusがなければ何も変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 28, 12, 0, 0).unwrap();
    let task = new_test_task_handle("非focus対象").unwrap();
    task.set_orig_status(Status::Pending).unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = None;
    let mut stdout = TestWriter::new();

    execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "選",
    )
    .unwrap();

    assert_eq!(focused_task_id_opt, None);
    assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
}

#[test]
fn task_tree表示commandは製品経路で必ず1回flushする() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("flush対象").unwrap();
    let _ = task.set_estimated_work_seconds(15 * 60);
    let _ = task.set_start_time(now);
    let task_id = task.get_id().unwrap();
    let commands = [
        "樹".to_string(),
        "条".to_string(),
        "根".to_string(),
        "葉".to_string(),
        "全".to_string(),
        "尾".to_string(),
        "今".to_string(),
        "単".to_string(),
        "暦".to_string(),
        "帯".to_string(),
        format!("見 {task_id}"),
        format!("選 {task_id}"),
        "親".to_string(),
        "子".to_string(),
        "深".to_string(),
        "上 next 15".to_string(),
    ];

    for command in commands {
        let mut task_repository = TestTaskRepository::new(task.clone(), now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let mut stdout = FlushTrackingWriter::successful(true);

        execute(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            &command,
        )
        .unwrap();

        assert_eq!(stdout.flush_count, 1, "{command}");
    }
}

#[test]
fn task_tree表示commandはflush_errorとbroken_pipeを製品経路で分類する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("flush error対象").unwrap();
    let task_id = task.get_id().unwrap();

    let execute_with_error = |kind| {
        let mut task_repository = TestTaskRepository::new(task.clone(), now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let mut stdout = FlushTrackingWriter::failing(kind);
        let result = execute(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            "樹",
        );
        (result, stdout.flush_count)
    };

    let (output_error, output_flush_count) = execute_with_error(std::io::ErrorKind::Other);
    assert!(matches!(
        output_error,
        Err(CommandError::Output(error)) if error.kind() == std::io::ErrorKind::Other
    ));
    assert_eq!(output_flush_count, 1);

    let (broken_pipe, broken_pipe_flush_count) = execute_with_error(std::io::ErrorKind::BrokenPipe);
    assert!(broken_pipe.is_ok());
    assert_eq!(broken_pipe_flush_count, 1);
}

#[test]
fn breakdownとsplitは製品経路で必ず1回flushする() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for command in ["下 child", "割 15 child", "待"] {
        let task = new_test_task_handle("flush対象").unwrap();
        let _ = task.set_estimated_work_seconds(30 * 60);
        let task_id = task.get_id().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let mut stdout = FlushTrackingWriter::successful(true);

        execute(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            command,
        )
        .unwrap();

        assert_eq!(stdout.flush_count, 1, "{command}");
    }
}

#[test]
fn breakdownとsplitはflush_errorとbroken_pipeを製品経路で分類する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for command in ["下 child", "割 15 child", "待"] {
        let execute_with_error = |kind| {
            let task = new_test_task_handle("flush error対象").unwrap();
            let _ = task.set_estimated_work_seconds(30 * 60);
            let task_id = task.get_id().unwrap();
            let mut task_repository = TestTaskRepository::new(task, now);
            let mut free_time_manager = TestFreeTimeManager::default();
            let mut focused_task_id_opt = Some(task_id);
            let mut stdout = FlushTrackingWriter::failing(kind);
            let result = execute(
                &mut stdout,
                &mut task_repository,
                &mut free_time_manager,
                &mut focused_task_id_opt,
                &now,
                command,
            );
            (result, stdout.flush_count)
        };

        let (output_error, output_flush_count) = execute_with_error(std::io::ErrorKind::Other);
        assert!(matches!(
            output_error,
            Err(CommandError::Output(error)) if error.kind() == std::io::ErrorKind::Other
        ));
        assert_eq!(output_flush_count, 1, "{command}");

        let (broken_pipe, broken_pipe_flush_count) =
            execute_with_error(std::io::ErrorKind::BrokenPipe);
        assert!(broken_pipe.is_ok(), "{command}");
        assert_eq!(broken_pipe_flush_count, 1, "{command}");
    }
}

#[test]
fn task属性更新commandは製品経路で必ず1回flushする() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    for command in [
        "〆 2026/08/20",
        "予 15",
        "揃 15",
        "実 20",
        "重 3",
        "名 renamed-task",
        "類 資",
        "働 5",
    ] {
        let task = new_test_task_handle("flush対象").unwrap();
        let task_id = task.get_id().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let parsed = parse_command(command, ParseMode::NonInteractive).unwrap();
        let mut stdout = FlushTrackingWriter::successful(true);

        execute_parsed(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            &parsed,
            OutcomeApplicationMode::Flushed,
        )
        .unwrap();

        assert_eq!(stdout.flush_count, 1, "{command}");
    }
}

#[test]
fn task属性更新commandはflush_errorとbroken_pipeを製品経路で分類する() {
    let execute_with_error = |error_kind| {
        let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
        let task = new_test_task_handle("flush error対象").unwrap();
        let task_id = task.get_id().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let parsed = parse_command("予 15", ParseMode::NonInteractive).unwrap();
        let mut stdout = FlushTrackingWriter::failing(error_kind);

        let result = execute_parsed(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            &parsed,
            OutcomeApplicationMode::Flushed,
        );
        (result, stdout.flush_count)
    };

    let (output_error, output_flush_count) = execute_with_error(std::io::ErrorKind::Other);
    assert!(matches!(
        output_error,
        Err(CommandError::Output(error)) if error.kind() == std::io::ErrorKind::Other
    ));
    assert_eq!(output_flush_count, 1);

    let (broken_pipe, broken_pipe_flush_count) = execute_with_error(std::io::ErrorKind::BrokenPipe);
    assert!(broken_pipe.is_ok());
    assert_eq!(broken_pipe_flush_count, 1);
}

#[test]
fn defer系の通常interactive_commandはflushしshortcutはflushしない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for command in [
        "後 09:30",
        "清",
        "逃",
        "押",
        "空 10:00",
        "集 10:00",
    ] {
        let task = new_test_task_handle("通常commandのflush対象").unwrap();
        let task_id = task.get_id().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let mut focus_selection_mode = FocusSelectionMode::highest_priority();
        focus_selection_mode.set_explicit(true);
        let mut stdout = FlushTrackingWriter::successful(true);

        execute_interactive_command(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            &mut focus_selection_mode,
            None,
            now,
            command,
        )
        .unwrap();

        assert_eq!(stdout.flush_count, 1, "{command}");
    }

    let task = new_test_task_handle("余剰引数ではflushしない対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();
    focus_selection_mode.set_explicit(true);
    let mut stdout = FlushTrackingWriter::successful(true);

    let result = execute_interactive_command(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &mut focus_selection_mode,
        None,
        now,
        "後 abc 日 extra",
    );

    assert!(matches!(
        result,
        Err(CommandError::Parse(ref error))
            if error.field() == "arguments"
                && error.reason() == "引数の個数が正しくありません"
                && error.usage() == "後 <量> [単位]"
    ));
    assert_eq!(stdout.flush_count, 0);
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));

    for command in ["t", "h", "D", "d", "w", "W", "y"] {
        let task = new_test_task_handle("shortcutのflush対象").unwrap();
        let task_id = task.get_id().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let mut focus_selection_mode = FocusSelectionMode::highest_priority();
        focus_selection_mode.set_explicit(true);
        let mut stdout = FlushTrackingWriter::successful(true);

        execute_interactive_command(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            &mut focus_selection_mode,
            None,
            now,
            command,
        )
        .unwrap();

        assert_eq!(stdout.flush_count, 0, "{command}");
    }
}

#[test]
fn interactive低優先度modeは共通outcome経路でfocusと表示を更新する() {
    let now = Local.with_ymd_and_hms(2026, 8, 18, 12, 0, 0).unwrap();
    let root = new_test_task_handle("root").unwrap();
    let high_priority_task = root.create_as_last_child(new_test_task_attr("高優先度候補"));
    let low_priority_task = root.create_as_last_child(new_test_task_attr("低優先度候補"));
    let high_priority_task_id = high_priority_task.get_id().unwrap();
    let low_priority_task_id = low_priority_task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(root, now);
    task_repository.highest_priority_leaf_task_id_opt = Some(high_priority_task_id);
    task_repository.defer_candidate_leaf_task_id_opt = Some(low_priority_task_id);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(high_priority_task_id);
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();
    let mut stdout = FlushTrackingWriter::successful(true);

    execute_interactive_command(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &mut focus_selection_mode,
        None,
        now,
        "低 3",
    )
    .unwrap();

    assert_eq!(
        focus_selection_mode,
        FocusSelectionMode::lowest_priority(3)
    );
    assert_eq!(focused_task_id_opt, Some(low_priority_task_id));
    assert_eq!(
        task_repository.last_defer_candidate_recent_threshold_opt,
        Some(Local.with_ymd_and_hms(2026, 8, 22, 6, 0, 0).unwrap())
    );
    assert_eq!(stdout.flush_count, 0);
    assert!(String::from_utf8(stdout.buffer)
        .unwrap()
        .contains("フォーカス選択モード: 低 3"));
}

#[test]
fn interactive高優先度modeはmessage出力失敗時に状態を変更せずerrorを返す() {
    let now = Local.with_ymd_and_hms(2026, 8, 18, 12, 0, 0).unwrap();
    let task = new_test_task_handle("高優先度出力失敗対象").unwrap();
    let task_id = task.get_id().unwrap();

    for error_kind in [
        std::io::ErrorKind::Other,
        std::io::ErrorKind::BrokenPipe,
    ] {
        let mut task_repository = TestTaskRepository::new(task.clone(), now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let mut focus_selection_mode = FocusSelectionMode::highest_priority();
        focus_selection_mode.set_explicit(true);
        let mut stdout = FailingNewlineWriter::always_failing(error_kind);

        let actual = execute_interactive_command(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            &mut focus_selection_mode,
            None,
            now,
            "高",
        );

        assert!(matches!(
            actual,
            Err(CommandError::Output(error)) if error.kind() == error_kind
        ));
        assert_eq!(focused_task_id_opt, Some(task_id));
        let mut expected_mode = FocusSelectionMode::highest_priority();
        expected_mode.set_explicit(true);
        assert_eq!(focus_selection_mode, expected_mode);
    }
}

#[test]
fn test_select_focus_task_id_高優先度modeでは最優先leafを返す() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("タスク").unwrap();
    let expected_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    task_repository.highest_priority_leaf_task_id_opt = Some(expected_id);

    let actual = select_focus_task_id(
        &mut task_repository,
        &FocusSelectionMode::highest_priority(),
    );

    assert_eq!(actual, Ok(Some(expected_id)));
}

#[test]
fn test_select_focus_task_id_低優先度modeでは0日と10日の完成閾値をrepositoryへ渡す() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    for (recent_days, expected_threshold) in [
        (0, Local.with_ymd_and_hms(2026, 8, 12, 6, 0, 0).unwrap()),
        (10, Local.with_ymd_and_hms(2026, 8, 22, 6, 0, 0).unwrap()),
    ] {
        let task = new_test_task_handle("タスク").unwrap();
        let expected_id = Uuid::new_v4();
        let mut task_repository = TestTaskRepository::new(task, now);
        task_repository.defer_candidate_leaf_task_id_opt = Some(expected_id);

        let actual = select_focus_task_id(
            &mut task_repository,
            &FocusSelectionMode::lowest_priority(recent_days),
        );

        assert_eq!(actual, Ok(Some(expected_id)));
        assert_eq!(
            task_repository.last_defer_candidate_recent_threshold_opt,
            Some(expected_threshold)
        );
    }
}

#[test]
fn test_select_focus_task_id_延期候補の日数範囲外を閾値errorにする() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("延期候補の日数範囲外").unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);

    let actual = select_focus_task_id(
        &mut task_repository,
        &FocusSelectionMode::lowest_priority(i64::MAX),
    );

    assert!(matches!(
        actual,
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "defer_candidate_threshold",
            datetime,
        }) if datetime == now
    ));
    assert_eq!(
        task_repository.last_defer_candidate_recent_threshold_opt,
        None
    );
}

#[test]
fn test_select_focus_task_id_延期候補の日時閾値errorを伝搬して状態を変更しない() {
    let now = maximum_local_datetime();
    let task = new_test_task_handle("日時閾値範囲外の延期候補").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let focused_task_id_opt = Some(task_id);
    let mut task_repository = TestTaskRepository::new(task, now);

    let actual = select_focus_task_id(
        &mut task_repository,
        &FocusSelectionMode::lowest_priority(3),
    );

    assert!(matches!(
        actual,
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "next_logical_date_start",
            datetime,
        }) if datetime == now
    ));
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert_eq!(
        task_repository.last_defer_candidate_recent_threshold_opt,
        None
    );
}

#[test]
fn test_execute_all_pendingタスクを予定時刻に含め_doneタスクを除外する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    let pending_task = new_test_task_handle("延期中タスク").unwrap();
    let _ = pending_task.set_start_time(now);
    let _ = pending_task.sync_clock(now);
    let _ = pending_task.set_pending_until(now + Duration::hours(2));
    let _ = pending_task.set_orig_status(Status::Pending);
    let pending_result = execute_command_for_test(
        pending_task.clone(),
        now,
        Some(pending_task.get_id().unwrap()),
        "全",
    );

    let done_task = new_test_task_handle("完了済みタスク").unwrap();
    let _ = done_task.set_start_time(now);
    let _ = done_task.sync_clock(now);
    let _ = done_task.set_orig_status(Status::Done);
    let done_result = execute_command_for_test(
        done_task.clone(),
        now,
        Some(done_task.get_id().unwrap()),
        "全",
    );

    assert!(pending_result.output.contains("延期中タスク"));
    assert!(pending_result.output.contains("14:00~14:15"));
    assert!(!done_result.output.contains("完了済みタスク"));
}

#[test]
fn completed_commandは製品handlerからapplication_queryを通して完了taskを表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let completed_at = Local.with_ymd_and_hms(2026, 8, 11, 8, 2, 3).unwrap();
    let project = new_test_task_handle("report project").unwrap();
    let project_id = project.get_id().unwrap();
    let parent = project
        .create_child(new_test_task_attr("report parent"))
        .unwrap();
    let task = parent
        .create_child(new_test_task_attr("完了レポート対象"))
        .unwrap();
    task.set_orig_status(Status::Done).unwrap();
    task.set_end_time_opt(Some(completed_at)).unwrap();
    task.set_actual_work_seconds(3 * 60 * 60).unwrap();
    task.set_estimated_work_seconds(60).unwrap();

    for command in ["済", "completed"] {
        let output = execute_calendar_command_with_ansi_color_for_test(
            command,
            now,
            project.clone(),
            None,
            false,
        );

        assert!(output.contains("project_id"), "{output}");
        assert!(output.contains("プロジェクト"), "{output}");
        assert!(output.contains(&project_id.to_string()), "{output}");
        assert!(output.contains("完了"));
        assert!(output.contains("08:02"));
        assert!(!output.contains("08:02:03"));
        assert!(output.contains("03:00:00"));
        assert!(output.contains("+02:59:00"));
        assert!(output.contains("完了レポート対象"));
        assert!(output.contains("利用可能: 06:00:00"), "{output}");
        assert!(output.contains("記録率: 50%"), "{output}");
        let lines = output.lines().collect::<Vec<_>>();
        let summary_index = lines
            .iter()
            .position(|line| line.starts_with("進行中:"))
            .unwrap();
        assert!(summary_index >= 2, "{output}");
        assert_eq!(lines[summary_index - 1], "", "{output}");
        assert!(lines[summary_index - 2].contains("完了レポート対象"), "{output}");
    }
}

#[test]
fn test_execute_all_project_categoryで絞り込む() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("カテゴリ対象タスク").unwrap();
    let _ = task.sync_clock(now);
    let _ = task.set_project_category_opt(Some(ProjectCategory::Investment));

    let matched =
        execute_command_for_test(task.clone(), now, Some(task.get_id().unwrap()), "全 資");
    let unmatched =
        execute_command_for_test(task.clone(), now, Some(task.get_id().unwrap()), "全 獲");

    assert!(matched.output.contains("カテゴリ対象タスク"));
    assert!(!unmatched.output.contains("カテゴリ対象タスク"));
}

#[test]
fn test_execute_allはspreadsheet_a_j列を製品formatterで出力する() {
    assert_show_all_spreadsheet_formatter_contract();
}

#[test]
fn show_allの製品経路はspreadsheet_formatterを使う() {
    assert_show_all_spreadsheet_formatter_contract();
}

#[test]
fn task_list製品経路はtask種別ごとの色で表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    let fixed = new_test_task_handle("固定task").unwrap();
    fixed.set_start_time(now).unwrap();
    fixed.set_fixed_start(true).unwrap();
    let fixed_output = execute_command_with_ansi_color_for_test(fixed, now, None, "全", true).output;
    assert!(
        fixed_output.contains("\x1b[38;5;127m固定task\x1b[39m"),
        "{fixed_output}"
    );

    let repetitive_root = new_test_task_handle("繰返root").unwrap();
    repetitive_root.set_estimated_work_seconds(0).unwrap();
    repetitive_root
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let repetitive = repetitive_root.create_as_last_child(new_test_task_attr("繰返task"));
    repetitive.set_start_time(now).unwrap();
    let repetitive_output = execute_command_with_ansi_color_for_test(
        repetitive_root,
        now,
        None,
        "全",
        true,
    )
    .output;
    assert!(
        repetitive_output.contains("\x1b[38;5;33m【繰】(7)繰返task\x1b[39m"),
        "{repetitive_output}"
    );

    let fixed_repetitive_root = new_test_task_handle("固定繰返root").unwrap();
    fixed_repetitive_root
        .set_estimated_work_seconds(0)
        .unwrap();
    fixed_repetitive_root
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let fixed_repetitive =
        fixed_repetitive_root.create_as_last_child(new_test_task_attr("固定繰返task"));
    fixed_repetitive.set_start_time(now).unwrap();
    fixed_repetitive.set_fixed_start(true).unwrap();
    let fixed_repetitive_output = execute_command_with_ansi_color_for_test(
        fixed_repetitive_root,
        now,
        None,
        "全",
        true,
    )
    .output;
    assert!(
        fixed_repetitive_output.contains("\x1b[38;5;127m【繰】(7)固定繰返task\x1b[39m"),
        "{fixed_repetitive_output}"
    );

    let non_repetitive = new_test_task_handle("単発task").unwrap();
    non_repetitive.set_start_time(now).unwrap();
    let non_repetitive_output = execute_command_with_ansi_color_for_test(
        non_repetitive,
        now,
        None,
        "全",
        true,
    )
    .output;
    assert!(
        non_repetitive_output.contains("\x1b[38;5;208m単発task\x1b[39m"),
        "{non_repetitive_output}"
    );
}

#[test]
fn task_list共有表示は全今尾で同じtask名配色を使う() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("共有表示task").unwrap();
    task.set_start_time(now).unwrap();

    for command in ["全", "今", "尾"] {
        let output = execute_command_with_ansi_color_for_test(
            task.clone(),
            now,
            Some(task.get_id().unwrap()),
            command,
            true,
        )
        .output;
        assert!(
            output.contains("\x1b[38;5;208m共有表示task\x1b[39m"),
            "{command}: {output}"
        );
    }
}

#[test]
fn task_list製品経路は犠牲候補iconを端末だけ紫で表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("犠牲候補task").unwrap();
    task.set_estimated_work_seconds(40 * 60).unwrap();
    task.set_start_time(now).unwrap();
    task.sync_clock(now).unwrap();
    let task_id = task.get_id().unwrap();

    let terminal_output = execute_command_with_ansi_color_for_test(
        task.clone(),
        now,
        Some(task_id),
        "全",
        true,
    )
    .output;
    assert!(
        terminal_output.contains("\x1b[38;5;129mA\x1b[39m"),
        "{terminal_output}"
    );

    let redirected_output = execute_command_for_test(task, now, Some(task_id), "全").output;
    assert!(redirected_output.contains(" A "), "{redirected_output}");
    assert!(!redirected_output.contains("\x1b["), "{redirected_output}");
}

#[test]
fn task_list製品経路は明日以降の締切を端末だけ明緑で表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("未来締切task").unwrap();
    task.set_start_time(now).unwrap();
    task.set_deadline_time_opt(Some(now + Duration::days(2)))
        .unwrap();

    let terminal_output = execute_command_with_ansi_color_for_test(
        task.clone(),
        now,
        None,
        "全",
        true,
    )
    .output;
    assert!(
        terminal_output.contains("\x1b[38;5;34m_____-002D\x1b[39m"),
        "{terminal_output}"
    );

    let redirected_output = execute_command_for_test(task, now, None, "全").output;
    assert!(redirected_output.contains("_____-002D"), "{redirected_output}");
    assert!(!redirected_output.contains("\x1b["), "{redirected_output}");
}

#[test]
fn task_list通常表示はcategory集計後の2空行をwriter固有newlineで維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("末尾空行確認用タスク").unwrap();
    let _ = task.set_estimated_work_seconds(30 * 60);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);

    for command in ["全", "尾 単", "単"] {
        let mut task_repository = TestTaskRepository::new(task.clone(), now);
        let mut free_time_manager = TestFreeTimeManager::with_free_minutes(60);
        let mut focused_task_id_opt = None;
        let mut stdout = TestWriter::new_with_newline_prefix("<newline>");

        execute(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            command,
        )
        .unwrap();

        let output = stdout.into_string();
        let lines = output.lines().collect::<Vec<_>>();
        assert!(
            lines[lines.len() - 3].starts_with("<newline>予定カテゴリ:"),
            "{command}: {output}"
        );
        assert_eq!(
            &lines[lines.len() - 2..],
            ["<newline>", "<newline>"],
            "{command}: category summary後は2空行"
        );
    }
}

#[test]
fn 単発filterはtask名の繰返表示文字列ではなくtyped反復属性を使う() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("名前に【繰】を含む単発task").unwrap();
    let _ = task.set_estimated_work_seconds(30 * 60);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);

    let result = execute_command_for_test(task, now, None, "単");

    assert!(
        result.output.contains("名前に【繰】を含む単発task"),
        "typed反復属性がないtaskは名前に表示markerを含んでも単発として表示する: {}",
        result.output
    );
}

#[test]
fn task_listはtask名の表示幅境界を維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let width_70_name = "a".repeat(70);
    let width_70_task = new_test_task_handle(&width_70_name).unwrap();
    let _ = width_70_task.set_estimated_work_seconds(30 * 60);
    let _ = width_70_task.set_start_time(now);
    let _ = width_70_task.set_pending_until(now);
    let _ = width_70_task.set_orig_status(Status::Pending);

    let width_71_name = "b".repeat(71);
    let width_71_task = new_test_task_handle(&width_71_name).unwrap();
    let _ = width_71_task.set_estimated_work_seconds(30 * 60);
    let _ = width_71_task.set_start_time(now);
    let _ = width_71_task.set_pending_until(now);
    let _ = width_71_task.set_orig_status(Status::Pending);

    let width_70_result = execute_command_for_test(width_70_task, now, None, "全");
    let width_71_result = execute_command_for_test(width_71_task, now, None, "全");

    assert!(
        width_70_result.output.contains(&width_70_name),
        "表示幅70のtask名は省略しない: {}",
        width_70_result.output
    );
    assert!(
        !width_70_result
            .output
            .contains(&format!("{width_70_name}...")),
        "表示幅70のtask名には省略記号を付けない: {}",
        width_70_result.output
    );
    assert!(
        width_71_result.output.contains(&format!("{width_71_name}...")),
        "表示幅70を超えた最初の文字まで表示して省略記号を付ける: {}",
        width_71_result.output
    );
}

#[test]
fn task_list検索はtyped_a_i列と名前の代表patternを製品経路で照合する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("typed検索対象task").unwrap();
    let _ = task.set_project_category_opt(Some(ProjectCategory::Sustaining));
    let _ = task.set_estimated_work_seconds(30 * 60);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);
    let task_id = task.get_id().unwrap();

    for pattern in [task_id.to_string(), "維".to_string(), "検索対象".to_string()] {
        let command = format!("全 {pattern}");
        let result = execute_command_for_test(task.clone(), now, None, &command);
        assert!(
            result.output.contains("typed検索対象task"),
            "{pattern}: {}",
            result.output
        );
    }
}

#[test]
fn 全vと全超は締切超過iconだけを表示し全締切filterは既存対象を維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let root_task = new_test_task_handle("締切filter root").unwrap();
    let _ = root_task.sync_clock(now);
    let _ = root_task.set_estimated_work_seconds(0);

    let mut overdue_attr = new_test_task_attr("予定上の締切超過task");
    overdue_attr.set_estimated_work_seconds(60 * 60);
    overdue_attr.set_start_time(now);
    overdue_attr
        .set_deadline_time_opt(Some(now + Duration::minutes(30)))
        .unwrap();
    let overdue_task = root_task.create_as_last_child(overdue_attr);
    let _ = overdue_task.sync_clock(now);

    let mut due_today_attr = new_test_task_attr("今日締切だが間に合うtask");
    due_today_attr.set_estimated_work_seconds(10 * 60);
    due_today_attr.set_start_time(now);
    due_today_attr
        .set_deadline_time_opt(Some(now + Duration::hours(2)))
        .unwrap();
    let due_today_task = root_task.create_as_last_child(due_today_attr);
    let _ = due_today_task.sync_clock(now);

    let mut name_match_attr = new_test_task_attr("saveを含む通常task");
    name_match_attr.set_estimated_work_seconds(10 * 60);
    name_match_attr.set_start_time(now);
    let name_match_task = root_task.create_as_last_child(name_match_attr);
    let _ = name_match_task.sync_clock(now);

    let mut japanese_alias_name_match_attr = new_test_task_attr("超重要だが間に合うtask");
    japanese_alias_name_match_attr.set_estimated_work_seconds(10 * 60);
    japanese_alias_name_match_attr.set_start_time(now);
    let japanese_alias_name_match_task =
        root_task.create_as_last_child(japanese_alias_name_match_attr);
    let _ = japanese_alias_name_match_task.sync_clock(now);

    let overdue_result = execute_command_for_test(root_task.clone(), now, None, "全 v");
    assert!(
        overdue_result.output.contains("予定上の締切超過task"),
        "v行を表示する: {}",
        overdue_result.output
    );
    assert!(
        !overdue_result.output.contains("今日締切だが間に合うtask"),
        "!行を除外する: {}",
        overdue_result.output
    );
    assert!(
        !overdue_result.output.contains("saveを含む通常task"),
        "task名中のvを検索一致させない: {}",
        overdue_result.output
    );
    assert!(
        !overdue_result.output.contains("超重要だが間に合うtask"),
        "締切超過しないtaskを除外する: {}",
        overdue_result.output
    );

    let japanese_alias_result =
        execute_command_for_test(root_task.clone(), now, None, "全 超");
    assert_eq!(japanese_alias_result.output, overdue_result.output);
    assert!(
        !japanese_alias_result
            .output
            .contains("超重要だが間に合うtask"),
        "task名中の超を検索一致させない: {}",
        japanese_alias_result.output
    );

    let deadline_result = execute_command_for_test(root_task, now, None, "全 〆");
    assert!(deadline_result.output.contains("予定上の締切超過task"));
    assert!(deadline_result.output.contains("今日締切だが間に合うtask"));
    assert!(!deadline_result.output.contains("saveを含む通常task"));
}

#[test]
fn task_list数値filterはtyped待ち属性のtaskを候補から除外する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let waiting_task = new_test_task_handle("数値filter待ちtask").unwrap();
    waiting_task.set_is_on_other_side(true).unwrap();
    let _ = waiting_task.set_estimated_work_seconds(30 * 60);
    let _ = waiting_task.set_start_time(now);
    let _ = waiting_task.set_pending_until(now);
    let _ = waiting_task.set_orig_status(Status::Pending);

    let result = execute_command_for_test(waiting_task, now, None, "全 60");

    assert!(
        !result.output.contains("数値filter待ちtask"),
        "typed待ち属性のtaskは空き時間候補へ含めない: {}",
        result.output
    );
}

#[test]
fn task_list数値filterは分割片でなくtask全体の残作業を比較する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let root = new_test_task_handle("候補選定fixture").unwrap();
    root.set_estimated_work_seconds(0).unwrap();
    let target = add_scheduled_child_for_test(&root, "分割対象", now, 120);
    let blocker = add_scheduled_child_for_test(
        &root,
        "固定予定",
        now + Duration::minutes(60),
        60,
    );
    blocker.set_fixed_start(true).unwrap();

    let repository = TestTaskRepository::new(root.clone(), now);
    let segments = crate::application::schedule_use_case::get_schedule(&repository)
        .unwrap()
        .into_iter()
        .filter(|segment| segment.actual_task_id() == Some(target.get_id().unwrap()))
        .map(|segment| segment.scheduled_work_seconds)
        .collect::<Vec<_>>();
    assert_eq!(segments, [60 * 60, 60 * 60]);

    let output = execute_show_all_command_for_test("全 90", now, root);
    assert!(!output.contains("分割対象"), "{output}");
}

#[test]
fn test_execute_all_締切順の予定時刻を表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let root_task = new_test_task_handle("親タスク").unwrap();
    let _ = root_task.sync_clock(now);
    let _ = root_task.set_estimated_work_seconds(0);

    let mut late_deadline_attr = new_test_task_attr("締切が遅いタスク");
    late_deadline_attr.set_estimated_work_seconds(30 * 60);
    late_deadline_attr.set_start_time(now);
    late_deadline_attr
        .set_deadline_time_opt(Some(now + Duration::hours(3)))
        .unwrap();
    let late_deadline_task = root_task.create_as_last_child(late_deadline_attr);
    let _ = late_deadline_task.sync_clock(now);

    let mut early_deadline_attr = new_test_task_attr("締切が早いタスク");
    early_deadline_attr.set_estimated_work_seconds(15 * 60);
    early_deadline_attr.set_start_time(now);
    early_deadline_attr
        .set_deadline_time_opt(Some(now + Duration::hours(2)))
        .unwrap();
    let early_deadline_task = root_task.create_as_last_child(early_deadline_attr);
    let _ = early_deadline_task.sync_clock(now);

    let result = execute_command_for_test(
        root_task.clone(),
        now,
        Some(root_task.get_id().unwrap()),
        "全",
    );
    let early_deadline_line = result
        .output
        .lines()
        .find(|line| line.contains("締切が早いタスク"))
        .expect("early-deadline task line");
    let late_deadline_line = result
        .output
        .lines()
        .find(|line| line.contains("締切が遅いタスク"))
        .expect("late-deadline task line");

    assert!(
        early_deadline_line.contains("12:00~12:15"),
        "unexpected schedule output: {}",
        result.output
    );
    assert!(
        late_deadline_line.contains("12:15~12:45"),
        "unexpected schedule output: {}",
        result.output
    );
}

#[test]
fn test_execute_all_締切差をlogical_date単位でd列へ表示する() {
    let now = Local.with_ymd_and_hms(2026, 9, 6, 10, 0, 0).unwrap();
    let task = TaskHandle::with_identity(
        "logical date締切表示",
        Uuid::from_u128(0x2026_0906),
        now,
    )
    .unwrap();
    task.set_estimated_work_seconds(30 * 60).unwrap();
    task.set_start_time(Local.with_ymd_and_hms(2026, 9, 6, 17, 30, 0).unwrap())
        .unwrap();
    task.set_fixed_start(true).unwrap();
    task.set_deadline_time_opt(Some(
        Local.with_ymd_and_hms(2026, 9, 7, 20, 0, 0).unwrap(),
    ))
    .unwrap();

    let result = execute_command_for_test(task, now, None, "全");
    let task_line = result
        .output
        .lines()
        .find(|line| line.contains("logical date締切表示"))
        .expect("task row");
    let columns = task_line.split_whitespace().collect::<Vec<_>>();

    assert_eq!(columns[3], "_____-001D");
}

#[test]
fn test_execute_all_締切iconとfilterは着手予定logical_dateを基準にする() {
    let now = Local.with_ymd_and_hms(2026, 9, 6, 10, 0, 0).unwrap();
    let root = new_test_task_handle("root").unwrap();
    let missed = add_scheduled_child_for_test(
        &root,
        "未来締切超過",
        Local.with_ymd_and_hms(2026, 9, 8, 7, 0, 0).unwrap(),
        60,
    );
    missed.set_fixed_start(true).unwrap();
    missed
        .set_deadline_time_opt(Some(
            Local.with_ymd_and_hms(2026, 9, 7, 20, 0, 0).unwrap(),
        ))
        .unwrap();
    let within = add_scheduled_child_for_test(
        &root,
        "未来締切内",
        Local.with_ymd_and_hms(2026, 9, 7, 18, 0, 0).unwrap(),
        60,
    );
    within.set_fixed_start(true).unwrap();
    within
        .set_deadline_time_opt(Some(
            Local.with_ymd_and_hms(2026, 9, 7, 20, 0, 0).unwrap(),
        ))
        .unwrap();
    let today = add_scheduled_child_for_test(
        &root,
        "当日締切内",
        Local.with_ymd_and_hms(2026, 9, 6, 18, 0, 0).unwrap(),
        60,
    );
    today.set_fixed_start(true).unwrap();
    today
        .set_deadline_time_opt(Some(
            Local.with_ymd_and_hms(2026, 9, 6, 20, 0, 0).unwrap(),
        ))
        .unwrap();

    for pattern in ["全 〆", "全 印"] {
        let filtered = execute_command_for_test(root.clone(), now, None, pattern);
        assert!(filtered.output.contains("未来締切超過"));
        assert!(filtered.output.contains("未来締切内"));
        assert!(filtered.output.contains("当日締切内"));
    }

    let overrun = execute_command_for_test(root.clone(), now, None, "全 超");
    assert!(overrun.output.contains("未来締切超過"));
    assert!(!overrun.output.contains("未来締切内"));

    let mut task_repository = TestTaskRepository::new(root, now);
    let mut free_time_manager = TestFreeTimeManager::with_free_minutes(24 * 60);
    let mut focused_task_id_opt = None;
    let mut stdout = TestWriter::new_for_pipe();
    execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "全",
    )
    .unwrap();
    let output = stdout.into_string();
    let icon_for = |name: &str| {
        output
            .lines()
            .find(|line| line.contains(name))
            .expect("task row")
            .split_whitespace()
            .nth(2)
            .expect("icon column")
    };

    assert_eq!(icon_for("未来締切超過"), "v");
    assert_eq!(icon_for("未来締切内"), "!");
    assert_eq!(icon_for("当日締切内"), "!");
}

#[test]
fn test_execute_all_絞り込み後の表示taskだけでlogical_date区切りを再計算する() {
    let now = Local.with_ymd_and_hms(2026, 9, 6, 10, 0, 0).unwrap();
    let root = new_test_task_handle("root").unwrap();
    for (name, start) in [
        (
            "空き日対象 今日",
            Local.with_ymd_and_hms(2026, 9, 6, 10, 0, 0).unwrap(),
        ),
        (
            "境界対象 今日",
            Local.with_ymd_and_hms(2026, 9, 6, 11, 0, 0).unwrap(),
        ),
        (
            "境界対象 翌日",
            Local.with_ymd_and_hms(2026, 9, 7, 10, 0, 0).unwrap(),
        ),
        (
            "検索不一致 中間日",
            Local.with_ymd_and_hms(2026, 9, 8, 10, 0, 0).unwrap(),
        ),
        (
            "空き日対象 空き後",
            Local.with_ymd_and_hms(2026, 9, 10, 10, 0, 0).unwrap(),
        ),
    ] {
        let task = add_scheduled_child_for_test(&root, name, start, 30);
        task.set_fixed_start(true).unwrap();
    }

    let date_boundary = "-".repeat(88);
    for supports_ansi_color in [false, true] {
        let gap_result = execute_command_with_ansi_color_for_test(
            root.clone(),
            now,
            None,
            "全 空き日対象",
            supports_ansi_color,
        );
        assert!(gap_result.output.contains("空き日対象 空き後"));
        assert!(gap_result.output.contains("空き日対象 今日"));
        assert!(!gap_result.output.contains("検索不一致 中間日"));
        assert!(gap_result.output.contains(&format!(
            "{}3日間の空き時間{}",
            "-".repeat(88),
            "-".repeat(54)
        )));

        let boundary_result = execute_command_with_ansi_color_for_test(
            root.clone(),
            now,
            None,
            "全 境界対象",
            supports_ansi_color,
        );
        assert!(boundary_result.output.contains("境界対象 翌日"));
        assert!(boundary_result.output.contains("境界対象 今日"));
        assert!(boundary_result
            .output
            .lines()
            .any(|line| line == date_boundary));

        let tail = execute_command_with_ansi_color_for_test(
            root.clone(),
            now,
            None,
            "尾 週",
            supports_ansi_color,
        );
        assert!(!tail.output.contains(&date_boundary));
        assert!(!tail.output.contains("日間の空き時間"));
    }
}

#[test]
fn test_execute_non_repetitive_表示taskのlogical_dateごとに区切る() {
    let now = Local.with_ymd_and_hms(2026, 9, 6, 10, 0, 0).unwrap();
    let root = new_test_task_handle("区切り検証root").unwrap();
    for (name, day, hour, minute) in [
        ("単発境界対象 同日", 6, 10, 0),
        ("単発境界対象 境界前", 7, 5, 59),
        ("単発境界対象 境界後", 7, 6, 0),
        ("単発境界対象 空き後", 10, 10, 0),
    ] {
        let start = Local
            .with_ymd_and_hms(2026, 9, day, hour, minute, 0)
            .unwrap();
        let task = add_scheduled_child_for_test(&root, name, start, 1);
        task.set_fixed_start(true).unwrap();
    }
    let repetitive = add_scheduled_child_for_test(
        &root,
        "除外対象反復task",
        Local.with_ymd_and_hms(2026, 9, 8, 10, 0, 0).unwrap(),
        1,
    );
    repetitive.set_fixed_start(true).unwrap();
    repetitive
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();

    let boundary = "-".repeat(88);
    let gap = format!("{}2日間の空き時間{}", "-".repeat(88), "-".repeat(54));
    for supports_ansi_color in [false, true] {
        let result = execute_command_with_ansi_color_for_test(
            root.clone(),
            now,
            None,
            "単",
            supports_ansi_color,
        );
        let all_filtered = execute_command_with_ansi_color_for_test(
            root.clone(),
            now,
            None,
            "全 単",
            supports_ansi_color,
        );
        assert_eq!(result.output, all_filtered.output);
        assert!(!result.output.contains("除外対象反復task"));
        let lines = result
            .output
            .lines()
            .filter(|line| {
                line.contains("単発境界対象")
                    || *line == boundary
                    || line.contains("日間の空き時間")
            })
            .collect::<Vec<_>>();
        assert_eq!(lines.len(), 6, "{}", result.output);
        assert!(lines[0].contains("空き後"));
        assert_eq!(lines[1], gap);
        assert!(lines[2].contains("境界後"));
        assert_eq!(lines[3], boundary);
        assert!(lines[4].contains("境界前"));
        assert!(lines[5].contains("同日"));
    }
}

#[test]
fn test_execute_all_06時をlogical_date境界として横線を表示する() {
    let now = Local.with_ymd_and_hms(2026, 9, 6, 10, 0, 0).unwrap();
    let root = new_test_task_handle("root").unwrap();
    for (name, start) in [
        (
            "06時境界対象 手前",
            Local.with_ymd_and_hms(2026, 9, 7, 5, 59, 0).unwrap(),
        ),
        (
            "06時境界対象 以降",
            Local.with_ymd_and_hms(2026, 9, 7, 6, 0, 0).unwrap(),
        ),
    ] {
        let task = add_scheduled_child_for_test(&root, name, start, 1);
        task.set_fixed_start(true).unwrap();
    }

    let result = execute_command_for_test(root, now, None, "全 06時境界対象");
    let date_boundary = "-".repeat(88);
    let relevant_lines = result
        .output
        .lines()
        .filter(|line| line.contains("06時境界対象") || *line == date_boundary.as_str())
        .collect::<Vec<_>>();

    assert_eq!(relevant_lines.len(), 3);
    assert!(relevant_lines[0].contains("以降"));
    assert_eq!(relevant_lines[1], date_boundary);
    assert!(relevant_lines[2].contains("手前"));
}

const EXPECTED_TODAY_PLAIN_TEXT: &str = concat!(
    "0000 00000000-0000-0000-0000-000020260811 ! ____-00:30 ",
    "08/11(火)-13:00~13:30 0 30 07 資 Web表示契約task\n",
    "---- ------------------------------------ - ---------- ",
    "--------------------- - -- -- 60分間の空き時間\n",
    "\n",
    "予定カテゴリ: 獲得 0.0時間(0% | 0%) / 維持 0.0時間(0% | 0%) / ",
    "回復 0.0時間(0% | 0%) / 投資 0.5時間(25% | 25%) / ",
    "消費 0.0時間(0% | 25%) / 未分類 0.0時間(0% | 25%)\n",
    "\n",
    "残り拘束時間は0.0時間です\n",
    "完了見込み日時は0.5時間後の2026/08/11 12:30:00です\n",
    "rep ρ = (0.50 + 0.00) / (0.50 + 0.00 + 12 + 0/60) = 0.04, Lq = 0.0\n",
    "one ρ = (0.50 + 0.00) / (0.50 + 0.00 + 12 + 0/60) = 0.04, Lq = 0.0\n",
    "\n",
);

#[test]
fn test_execute_今_plain出力の全文を固定する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = TaskHandle::with_identity(
        "Web表示契約task",
        Uuid::from_u128(0x2026_0811),
        now,
    )
    .unwrap();
    task.set_estimated_work_seconds(30 * 60).unwrap();
    task.set_start_time(now + Duration::hours(1)).unwrap();
    task.set_fixed_start(true).unwrap();
    task.set_deadline_time_opt(Some(now + Duration::hours(2)))
        .unwrap();
    task.set_priority(7).unwrap();
    task.set_project_category_opt(Some(ProjectCategory::Investment))
        .unwrap();
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::with_free_minutes(120);
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new_for_pipe();

    execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "今",
    )
    .unwrap();

    let actual = stdout.into_string();
    assert!(!actual.contains("\x1b["));
    assert_eq!(actual, EXPECTED_TODAY_PLAIN_TEXT);
}

#[test]
fn test_execute_new_新規projectを7日後の論理日までpendingで作成する() {
    for (command, hour, minute, expected_day) in [("新", 5, 59, 17), ("new", 6, 0, 18)] {
        let now = Local.with_ymd_and_hms(2026, 8, 11, hour, minute, 0).unwrap();
        let original_task = new_test_task_handle("existing task").unwrap();
        let result = execute_command_for_test(
            original_task.clone(),
            now,
            Some(original_task.get_id().unwrap()),
            &format!("{command} project 30"),
        );

        assert_eq!(result.task.get_name().unwrap(), "project");
        assert_eq!(result.task.get_priority().unwrap(), 5);
        assert_eq!(result.task.get_estimated_work_seconds().unwrap(), 30 * 60);
        assert_eq!(result.task.get_orig_status().unwrap(), Status::Pending);
        assert_eq!(
            result.task.get_pending_until().unwrap(),
            Local.with_ymd_and_hms(2026, 8, expected_day, 6, 0, 0).unwrap()
        );
        assert_eq!(result.focused_task_id_opt, Some(result.task.get_id().unwrap()));
    }
}

#[test]
fn test_execute_unplanned_延期と見積もりを省略して即時着手可能で作成する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let original_task = new_test_task_handle("既存タスク").unwrap();
    let result = execute_command_for_test(
        original_task.clone(),
        now,
        Some(original_task.get_id().unwrap()),
        "突 割り込みproject",
    );

    assert_eq!(result.task.get_name().unwrap(), "割り込みproject");
    assert_eq!(result.task.get_orig_status().unwrap(), Status::Todo);
    assert_eq!(result.task.get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(
        result.focused_task_id_opt,
        Some(result.task.get_id().unwrap())
    );
}

#[test]
fn test_project作成commandの製品handler経路がtyped_fieldと表示とfocusを反映する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    let new_root = new_test_task_handle("既存").unwrap();
    let new_result = execute_command_for_test(
        new_root.clone(),
        now,
        Some(new_root.get_id().unwrap()),
        "新 新規 25",
    );
    assert_eq!(new_result.task.get_name().unwrap(), "新規");
    assert_eq!(
        new_result.task.get_estimated_work_seconds().unwrap(),
        25 * 60
    );
    assert_eq!(
        new_result.focused_task_id_opt,
        Some(new_result.task.get_id().unwrap())
    );

    let hobby_root = new_test_task_handle("既存").unwrap();
    let hobby_result = execute_command_for_test(
        hobby_root.clone(),
        now,
        Some(hobby_root.get_id().unwrap()),
        "遊 趣味 20",
    );
    assert_eq!(hobby_result.task.get_name().unwrap(), "趣味");
    assert_eq!(
        hobby_result.task.get_pending_until().unwrap(),
        try_next_logical_date_start(now).unwrap() + Duration::days(1399)
    );

    let unplanned_root = new_test_task_handle("既存").unwrap();
    let unplanned_result = execute_command_for_test(
        unplanned_root.clone(),
        now,
        Some(unplanned_root.get_id().unwrap()),
        "突 割り込み 10",
    );
    assert_eq!(unplanned_result.task.get_name().unwrap(), "割り込み");
    assert_eq!(
        unplanned_result.task.get_orig_status().unwrap(),
        Status::Todo
    );

    let sequential_root = new_test_task_handle("親").unwrap();
    let sequential_result = execute_command_for_test(
        sequential_root.clone(),
        now,
        Some(sequential_root.get_id().unwrap()),
        "連 手順 15 2 3 章",
    );
    let sequential_children = sequential_result.task.get_children().unwrap();
    assert_eq!(sequential_children[0].get_name().unwrap(), "手順 3-章");
    assert_eq!(
        sequential_result.focused_task_id_opt,
        Some(
            sequential_children[0].get_children().unwrap()[0]
                .get_id()
                .unwrap()
        )
    );

    let repeat_root = new_test_task_handle("親").unwrap();
    let repeat_result = execute_command_for_test(
        repeat_root.clone(),
        now,
        Some(repeat_root.get_id().unwrap()),
        "繰 習慣 10 1 09:00 10:00",
    );
    assert_eq!(repeat_result.task.get_children().unwrap().len(), 1);
    assert!(repeat_result.output.contains("習慣"));

    let appointment_task = new_test_task_handle("予定").unwrap();
    let appointment_id = appointment_task.get_id().unwrap();
    let appointment_result =
        execute_command_for_test(appointment_task, now, Some(appointment_id), "約 14:30 8/12");
    assert_eq!(
        appointment_result.task.get_start_time().unwrap(),
        Local.with_ymd_and_hms(2026, 8, 12, 14, 30, 0).unwrap()
    );
    assert!(appointment_result.task.get_fixed_start().unwrap());
    assert!(appointment_result.task.get_atomic().unwrap());
    assert_eq!(appointment_result.focused_task_id_opt, Some(appointment_id));

    let start_task = new_test_task_handle("開始").unwrap();
    start_task.set_fixed_start(true).unwrap();
    start_task.set_atomic(true).unwrap();
    let start_id = start_task.get_id().unwrap();
    let start_result = execute_command_for_test(start_task, now, Some(start_id), "始 16:45 8/13");
    assert_eq!(
        start_result.task.get_start_time().unwrap(),
        Local.with_ymd_and_hms(2026, 8, 13, 16, 45, 0).unwrap()
    );
    assert!(!start_result.task.get_fixed_start().unwrap());
    assert!(start_result.task.get_atomic().unwrap());

    for invalid_command in ["新 123 10", "連 手順 -1 1 2", "繰 習慣 -1 1 09:00 10:00"] {
        let task = new_test_task_handle("変更なし").unwrap();
        let result = execute_command_for_test(
            task.clone(),
            now,
            Some(task.get_id().unwrap()),
            invalid_command,
        );
        assert_eq!(result.task.get_name().unwrap(), "変更なし");
        assert!(result.task.get_children().unwrap().is_empty());
    }
}

#[test]
fn test_execute_breakdown_直列の子を作り締切を継承して末端へfocusする() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let deadline = Local.with_ymd_and_hms(2026, 8, 20, 23, 59, 59).unwrap();
    let parent_task = new_test_task_handle("親タスク").unwrap();
    let _ = parent_task.sync_clock(now);
    let _ = parent_task.set_deadline_time_opt(Some(deadline));

    let result = execute_command_for_test(
        parent_task.clone(),
        now,
        Some(parent_task.get_id().unwrap()),
        "下 段階A 段階B 段階C",
    );
    let mut current = result.task;
    let mut displayed_positions = Vec::new();
    for name in ["段階A", "段階B", "段階C"] {
        let children = current.get_children().unwrap();
        assert_eq!(children.len(), 1);
        current = children[0].clone();
        assert_eq!(current.get_name().unwrap(), name);
        assert_eq!(current.get_deadline_time_opt().unwrap(), Some(deadline));
        let displayed = format!("{} {name}", current.get_id().unwrap());
        displayed_positions.push(result.output.find(&displayed).unwrap());
    }
    assert!(displayed_positions.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(result.focused_task_id_opt, Some(current.get_id().unwrap()));
    assert!(current.get_children().unwrap().is_empty());
}

#[test]
fn breakdownとsplitは親の実効pendingから保留期限を決める() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let past = now - Duration::hours(1);
    let future = now + Duration::hours(2);
    let later = future + Duration::hours(1);
    let deadline = now + Duration::hours(1);
    let cases = [
        (Status::Pending, future, later, None, Some(future)),
        (Status::Pending, now, past, None, Some(now)),
        (Status::Todo, past, future, None, Some(future)),
        (Status::Todo, later, future, None, Some(future)),
        (Status::Pending, past, future, None, Some(future)),
        (Status::Pending, past, past, None, None),
        (Status::Todo, future, past, None, None),
        (Status::Done, future, future, None, None),
        (
            Status::Todo,
            past,
            future,
            Some(deadline),
            Some(deadline - Duration::minutes(20)),
        ),
    ];

    for (command, child_count) in [
        ("下 段階A 段階B", 2),
        ("breakdown 段階A 段階B", 2),
        ("bd 段階A 段階B", 2),
        ("割 15 段階A", 1),
        ("split 15 段階A", 1),
        ("sp 15 段階A", 1),
    ] {
        for (parent_status, pending_until, start, deadline, expected_pending_until) in cases {
            let parent = new_test_task_handle("親タスク").unwrap();
            parent.sync_clock(now).unwrap();
            parent.set_start_time(start).unwrap();
            parent.set_deadline_time_opt(deadline).unwrap();
            parent.set_pending_until(pending_until).unwrap();
            parent.set_orig_status(parent_status).unwrap();
            let expected_status = if expected_pending_until.is_some() {
                Status::Pending
            } else {
                Status::Todo
            };
            let result =
                execute_command_for_test(parent.clone(), now, Some(parent.get_id().unwrap()), command);
            let mut task = result.task;
            for _ in 0..child_count {
                let children = task.get_children().unwrap();
                assert_eq!(children.len(), 1, "{command}");
                task = children[0].clone();
                assert_eq!(task.get_orig_status().unwrap(), expected_status, "{command}");
                task.sync_clock(now).unwrap();
                assert_eq!(task.get_status().unwrap(), expected_status, "{command}");
                if let Some(expected) = expected_pending_until {
                    assert_eq!(task.get_pending_until().unwrap(), expected, "{command}");
                }
            }
        }
    }
}

#[test]
fn breakdownの別名も直列の子を作る() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    for command in ["breakdown", "bd"] {
        let parent = new_test_task_handle("対象").unwrap();
        let result = execute_command_for_test(
            parent.clone(),
            now,
            Some(parent.get_id().unwrap()),
            &format!("{command} 段階A 段階B"),
        );
        let first = result.task.get_children().unwrap().remove(0);
        let second = first.get_children().unwrap().remove(0);
        assert_eq!(first.get_name().unwrap(), "段階A");
        assert_eq!(second.get_name().unwrap(), "段階B");
        assert_eq!(result.focused_task_id_opt, Some(second.get_id().unwrap()));
    }
}

#[test]
fn breakdownは65件の入力で既存taskを変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let parent = new_test_task_handle("対象").unwrap();
    let parent_id = parent.get_id().unwrap();
    let names = (0..65)
        .map(|index| format!("段階{index}"))
        .collect::<Vec<_>>()
        .join(" ");

    let result = execute_command_for_test(parent, now, Some(parent_id), &format!("下 {names}"));

    assert!(result.task.get_children().unwrap().is_empty());
    assert_eq!(result.focused_task_id_opt, Some(parent_id));
    assert!(result.output.contains("must contain at most 64 names"));
}

#[test]
fn test_execute_breakdown_数値を含む引数では子を作らない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let parent_task = new_test_task_handle("親タスク").unwrap();
    let parent_task_id = parent_task.get_id().unwrap();

    let result = execute_command_for_test(parent_task, now, Some(parent_task_id), "下 子タスク 15");

    assert!(result.task.get_children().unwrap().is_empty());
    assert_eq!(result.focused_task_id_opt, Some(parent_task_id));
}

#[test]
fn test_execute_breakdown_親に締切がなければ子も締切なしで作る() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let parent_task = new_test_task_handle("親タスク").unwrap();

    let result = execute_command_for_test(
        parent_task.clone(),
        now,
        Some(parent_task.get_id().unwrap()),
        "下 子タスク",
    );
    let children = result.task.get_children().unwrap();

    assert_eq!(children.len(), 1);
    assert_eq!(children[0].get_deadline_time_opt().unwrap(), None);
}

#[test]
fn test_execute_wait_相手待ちにしてfocusを維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("待機対象").unwrap();
    let task_id = task.get_id().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "待");

    assert!(result.task.get_is_on_other_side().unwrap());
    assert_eq!(result.focused_task_id_opt, Some(task_id));
}

#[test]
fn test_execute_next_up_数値名と負の見積もりでは変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for command in [
        "上 123 10",
        "上 新しい親 -1",
        "上 新しい親 abc",
        "上 新しい親 9223372036854775808",
    ] {
        let root = new_test_task_handle("root").unwrap();
        let focused = root.create_as_last_child(new_test_task_attr("focus"));
        let result = execute_command_for_test(root, now, Some(focused.get_id().unwrap()), command);

        assert_eq!(result.task.get_children().unwrap().len(), 1);
        assert_eq!(
            result.task.get_children().unwrap()[0].get_name().unwrap(),
            "focus"
        );
        assert_eq!(result.focused_task_id_opt, Some(focused.get_id().unwrap()));
    }
}

#[test]
fn test_execute_next_up_入力不正とfocusなしではidentityを消費しない() {
    let assert_identity_not_consumed =
        |focused_task_opt: Option<TaskHandle>,
         name: &str,
         estimated_minutes: Option<i64>,
         expected: Result<Option<Uuid>, ApplicationError>| {
            let operation_now = Local.with_ymd_and_hms(2026, 8, 19, 14, 30, 0).unwrap();
            let id_generator_call_count = Cell::new(0);
            let mut next_id = || {
                id_generator_call_count.set(id_generator_call_count.get() + 1);
                Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap()
            };
            let mut factory = TaskFactory::new(operation_now, &mut next_id);
            let mut focused_task_id_opt =
                focused_task_opt.as_ref().map(|task| task.get_id().unwrap());

            let actual = execute_next_up(
                &mut focused_task_id_opt,
                &focused_task_opt,
                name,
                &estimated_minutes,
                &mut factory,
            );

            assert_eq!(actual, expected);
            assert_eq!(id_generator_call_count.get(), 0);
        };

    let root = new_test_task_handle("root").unwrap();
    let focused = root.create_as_last_child(new_test_task_attr("focused"));
    assert_identity_not_consumed(
        Some(focused.clone()),
        "123",
        Some(10),
        Err(ApplicationError::InvalidInput {
            field: "name",
            reason: "must not be an integer-only name",
        }),
    );
    assert_identity_not_consumed(
        Some(focused),
        "new parent",
        Some(-1),
        Err(ApplicationError::InvalidInput {
            field: "estimated_work_minutes",
            reason: "must not be negative",
        }),
    );
    assert_identity_not_consumed(None, "new parent", Some(10), Ok(None));
}

#[test]
fn test_execute_next_up_rootへの親追加失敗を構造化errorで返す() {
    let operation_now = Local.with_ymd_and_hms(2026, 8, 19, 14, 30, 0).unwrap();
    let id_generator_call_count = Cell::new(0);
    let mut next_id = || {
        id_generator_call_count.set(id_generator_call_count.get() + 1);
        Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap()
    };
    let mut factory = TaskFactory::new(operation_now, &mut next_id);
    let root = new_test_task_handle("root").unwrap();
    let mut focused_task_id_opt = Some(root.get_id().unwrap());
    let before_estimated_work_seconds = root.get_estimated_work_seconds().unwrap();

    let actual = execute_next_up(
        &mut focused_task_id_opt,
        &Some(root.clone()),
        "new parent",
        &Some(10),
        &mut factory,
    );

    assert_eq!(
        actual,
        Err(ApplicationError::TaskTree(TaskTreeError::RootOperation))
    );
    assert_eq!(
        root.get_estimated_work_seconds().unwrap(),
        before_estimated_work_seconds
    );
    assert_eq!(focused_task_id_opt, Some(root.get_id().unwrap()));
    assert_eq!(id_generator_call_count.get(), 0);
}

#[test]
fn test_execute_next_up_task生成contextと既存の親挿入契約を固定する() {
    let operation_now = Local.with_ymd_and_hms(2026, 8, 19, 14, 30, 0).unwrap();
    let deadline = operation_now + Duration::days(2);
    let expected_new_parent_id = Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap();
    let mut next_id = || expected_new_parent_id;
    let mut factory = TaskFactory::new(operation_now, &mut next_id);

    let root = new_test_task_handle("root").unwrap();
    root.set_deadline_time_opt(Some(deadline)).unwrap();
    root.set_estimated_work_seconds(120 * 60).unwrap();
    let focused = root.create_as_last_child(new_test_task_attr("focused"));
    let focused_id = focused.get_id().unwrap();
    let mut focused_task_id_opt = Some(focused_id);

    let actual = execute_next_up(
        &mut focused_task_id_opt,
        &Some(focused),
        "new parent",
        &Some(15),
        &mut factory,
    );

    assert_eq!(actual, Ok(Some(expected_new_parent_id)));
    assert_eq!(focused_task_id_opt, Some(expected_new_parent_id));
    assert_eq!(root.get_estimated_work_seconds().unwrap(), 105 * 60);

    let root_children = root.get_children().unwrap();
    assert_eq!(root_children.len(), 1);
    let new_parent = &root_children[0];
    assert_eq!(new_parent.get_id().unwrap(), expected_new_parent_id);
    assert_eq!(new_parent.get_name().unwrap(), "new parent");
    assert_eq!(new_parent.get_start_time().unwrap(), operation_now);
    assert_eq!(new_parent.get_deadline_time_opt().unwrap(), Some(deadline));
    assert_eq!(new_parent.get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(
        new_parent.get_children().unwrap()[0].get_id().unwrap(),
        focused_id
    );
}

#[test]
fn test_execute_sequential_数値名と負の見積もりでは変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for command in ["連 123 10 1 2", "連 子 -1 1 2"] {
        let root = new_test_task_handle("root").unwrap();
        let result =
            execute_command_for_test(root.clone(), now, Some(root.get_id().unwrap()), command);

        assert!(result
            .task
            .get_children()
            .expect("command result tree must be readable")
            .is_empty());
        assert_eq!(result.focused_task_id_opt, Some(root.get_id().unwrap()));
    }
}

#[test]
fn test_execute_split_負数は親に残す時間として扱う() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let root = new_test_task_handle("root").unwrap();
    let _ = root.set_estimated_work_seconds(100 * 60);

    let result =
        execute_command_for_test(root.clone(), now, Some(root.get_id().unwrap()), "割 -15 子");
    let children = result
        .task
        .get_children()
        .expect("split result tree must be readable");
    let child = &children[0];

    assert_eq!(result.task.get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(child.get_name().unwrap(), "子");
    assert_eq!(child.get_estimated_work_seconds().unwrap(), 85 * 60);
    assert_eq!(result.focused_task_id_opt, Some(child.get_id().unwrap()));
}

#[test]
fn test_execute_split_数値名とoverflowでは変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for command in [
        "割 -15 123",
        "割 -9223372036854775808 子",
        "割 9223372036854775807 子",
    ] {
        let root = new_test_task_handle("root").unwrap();
        let _ = root.set_estimated_work_seconds(100 * 60);
        let result =
            execute_command_for_test(root.clone(), now, Some(root.get_id().unwrap()), command);

        assert_eq!(result.task.get_estimated_work_seconds().unwrap(), 100 * 60);
        assert!(result
            .task
            .get_children()
            .expect("command result tree must be readable")
            .is_empty());
        assert_eq!(result.focused_task_id_opt, Some(root.get_id().unwrap()));
    }
}

#[test]
fn test_defer_対話の日数と日付指定は最初の空き時刻まで保留する() {
    let mut free_time_manager = FreeTimeManager::new();
    let directory = TestStorageDir::new();
    std::fs::create_dir_all(&directory.path).unwrap();
    let busy_time_slots = directory.path.join("busy_time_slots.yaml");
    std::fs::write(
        &busy_time_slots,
        crate::test_support::weekly_busy_time_slots_yaml(|_| {
            &[("01:00", 60), ("05:30", 120), ("07:00", 45), ("07:45", 15)]
        }),
    )
    .unwrap();
    free_time_manager
        .load_busy_time_slots_from_file(busy_time_slots.to_str().unwrap())
        .unwrap();

    let boundary = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let before_boundary = boundary - Duration::seconds(1);
    let after_boundary = boundary + Duration::milliseconds(1_500);
    let first_open = Local.with_ymd_and_hms(2026, 8, 11, 8, 0, 0).unwrap();
    let next_year_open = Local.with_ymd_and_hms(2027, 8, 11, 8, 0, 0).unwrap();
    let past_date_time = Local.with_ymd_and_hms(2026, 8, 10, 6, 0, 1).unwrap();
    let explicit_time = Local.with_ymd_and_hms(2026, 8, 12, 1, 30, 1).unwrap();
    let free_now = first_open + Duration::milliseconds(17_250);
    let after_day_end = Local.with_ymd_and_hms(2026, 8, 12, 1, 0, 0).unwrap();
    for (command, now, expected) in [
        ("d", before_boundary, first_open),
        ("後 1日", before_boundary, first_open),
        ("後 明", before_boundary, first_open),
        ("d", boundary, first_open + Duration::days(1)),
        ("後 1 日", boundary, first_open + Duration::days(1)),
        ("後 明", boundary, first_open + Duration::days(1)),
        ("後 3日", boundary, first_open + Duration::days(3)),
        ("後 3 日", boundary, first_open + Duration::days(3)),
        ("defer 3 days", boundary, first_open + Duration::days(3)),
        ("後 7日", before_boundary, first_open + Duration::days(6)),
        ("w", before_boundary, first_open + Duration::days(6)),
        ("後 7日", boundary, first_open + Duration::days(7)),
        ("w", boundary, first_open + Duration::days(7)),
        ("後 7日", after_boundary, first_open + Duration::days(7)),
        ("w", after_boundary, first_open + Duration::days(7)),
        ("後 火", before_boundary, first_open),
        ("後 火", boundary, first_open + Duration::days(7)),
        ("後 8/11", before_boundary, first_open),
        ("後 8/11", boundary, first_open),
        ("後 8/11", after_boundary, next_year_open),
        ("後 2026/08/13", boundary, first_open + Duration::days(2)),
        ("後 2026/08/11", after_boundary, first_open),
        ("後 2026/08/11", free_now, free_now),
        ("後 2026/08/11", after_day_end, first_open + Duration::days(1)),
        ("後 2026/08/10", boundary, past_date_time),
        ("後 25:30", boundary, explicit_time),
        ("後 0日", boundary, boundary),
        ("後 -1日", boundary, boundary),
        ("後 -1 日", boundary, boundary),
    ] {
        let task = crate::test_support::new_task_handle_at(
            "defer contract task",
            now - Duration::hours(1),
        )
        .unwrap();
        let mut focus = Some(task.get_id().unwrap());
        let mut repository = TestTaskRepository::new(task.clone(), now);
        repository.highest_priority_leaf_task_id_opt = None;
        let mut selection = FocusSelectionMode::highest_priority();
        selection.set_explicit(true);

        execute_interactive_command(
            &mut TestWriter::new(),
            &mut repository,
            &mut free_time_manager,
            &mut focus,
            &now,
            &mut selection,
            None,
            now,
            command,
        )
        .unwrap();

        assert_eq!(
            task.get_orig_status().unwrap(),
            Status::Pending,
            "{command}"
        );
        assert_eq!(task.get_pending_until().unwrap(), expected, "{command}");
        assert_eq!(focus, None, "{command}");
    }
}

#[test]
fn test_defer_対話のwと7日指定は空きがない週にエラーを表示して状態を維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    for command in ["後 7日", "w"] {
        let task = crate::test_support::new_task_handle_at("延期対象", now).unwrap();
        let task_id = task.get_id().unwrap();
        let original = task.snapshot().unwrap();
        let mut repository = TestTaskRepository::new(task.clone(), now);
        repository.highest_priority_leaf_task_id_opt = None;
        let mut focus = Some(task_id);
        let mut stdout = TestWriter::new_for_pipe();

        execute_interactive_command(
            &mut stdout,
            &mut repository,
            &mut TestFreeTimeManager::with_free_minutes(0),
            &mut focus,
            &now,
            &mut FocusSelectionMode::highest_priority(),
            None,
            now,
            command,
        )
        .unwrap();

        let output = stdout.into_string();
        assert!(output.contains("[Error]"), "{command}: {output}");
        assert!(
            output.contains("延期先の7論理日に空き時間がありません"),
            "{command}: {output}"
        );
        assert_eq!(task.snapshot().unwrap(), original, "{command}");
        assert_eq!(focus, Some(task_id), "{command}");
    }
}

#[test]
fn test_defer_日次終端まで空きがなければ翌日に進み空きのない週は保留しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let next_free_time = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let directory = TestStorageDir::new();
    std::fs::create_dir_all(&directory.path).unwrap();
    let busy_time_slots = directory.path.join("busy_time_slots.yaml");
    let config = SchronuConfig {
        end_of_day_offset_minutes: -360,
        ..SchronuConfig::default()
    };
    let mut free_time_manager = FreeTimeManager::new();

    for expected in [Some(next_free_time), None] {
        std::fs::write(
            &busy_time_slots,
            crate::test_support::weekly_busy_time_slots_yaml(|day| {
                if day == chrono::Weekday::Wed || expected.is_none() {
                    &[("06:00", 720)]
                } else {
                    &[]
                }
            }),
        )
        .unwrap();
        free_time_manager
            .load_busy_time_slots_from_file(busy_time_slots.to_str().unwrap())
            .unwrap();

        let task = crate::test_support::new_task_handle_at("defer cutoff contract", now).unwrap();
        let task_id = task.get_id().unwrap();
        let original = task.snapshot().unwrap();
        let mut focus = Some(task_id);
        let mut repository = TestTaskRepository::new(task.clone(), now);
        let result = RuntimeDeferCommandContext {
            task_repository: &mut repository,
            free_time_manager: &mut free_time_manager,
            focused_task_id_opt: &mut focus,
            config: &config,
        }
        .defer_on_date(&super::command::DeferDate::Weekday(chrono::Weekday::Wed));

        if let Some(expected) = expected {
            result.unwrap();
            assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
            assert_eq!(task.get_pending_until().unwrap(), expected);
            assert_eq!(focus, None);
        } else {
            assert!(matches!(
                result,
                Err(DeferCommandError::Application(
                    ApplicationError::InvalidInput {
                        field: "busy_time_slot",
                        ..
                    }
                ))
            ));
            assert_eq!(task.snapshot().unwrap(), original);
            assert_eq!(focus, Some(task_id));
        }
    }
}

#[test]
fn test_execute_defer_指定時間までpendingにしてfocusを外す() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("延期対象").unwrap();

    let result =
        execute_command_for_test(task.clone(), now, Some(task.get_id().unwrap()), "後 5 分");

    assert_eq!(result.task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        result.task.get_pending_until().unwrap(),
        now + Duration::minutes(5)
    );
    assert_eq!(result.focused_task_id_opt, None);
}

#[test]
fn test_execute_defer_余剰引数を拒否して状態を維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("余剰引数の延期対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();

    for command in ["後 2 DAYS extra", "後 abc 日 extra"] {
        let result = execute_command_for_test(task.clone(), now, Some(task_id), command);

        assert_eq!(result.task.get_orig_status().unwrap(), Status::Todo);
        assert_eq!(result.task.snapshot().unwrap(), original_snapshot);
        assert_eq!(result.focused_task_id_opt, Some(task_id));
        assert!(result.output.contains(
            "[Error] 入力エラー: arguments: 引数の個数が正しくありません (コマンド: 後, 使い方: 後 <量> [単位])"
        ));
    }
}

#[test]
fn test_execute_defer_翌朝計算不能を情報付きerrorにして状態を変更しない() {
    let now = maximum_local_datetime();
    let task = new_test_task_handle("日時範囲外の延期対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut focused_task_id_opt = Some(task_id);

    let actual = execute_defer(&mut task_repository, &mut focused_task_id_opt, 1, "日");

    assert_eq!(
        actual,
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "next_logical_date_start",
            datetime: now,
        })
    );
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
}

#[test]
fn test_execute_defer_巨大な日数を即座に情報付きerrorにして状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 21, 12, 0, 0).unwrap();
    assert_eq!(defer_logical_date_target(now, 0), Ok(now));
    assert_eq!(defer_logical_date_target(now, -1), Ok(now));
    assert_eq!(
        defer_logical_date_target(now, i64::MAX),
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "defer_logical_dates",
            datetime: now,
        })
    );
    let task = new_test_task_handle("巨大日数の延期対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut focused_task_id_opt = Some(task_id);

    let actual = RuntimeDeferCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut FreeTimeManager::new(),
        focused_task_id_opt: &mut focused_task_id_opt,
        config: active_config(),
    }
    .defer(i64::MAX, "日");

    assert!(matches!(
        actual,
        Err(DeferCommandError::Application(ApplicationError::LogicalDateOutOfRange {
            operation: "defer_logical_dates",
            datetime,
        })) if datetime == now
    ));
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
}

#[test]
fn test_runtime_defer_shortcut_翌朝計算不能を情報付きerrorにして状態を変更しない() {
    for shortcut in ["next_morning", "next_week", "five_years"] {
        let now = maximum_local_datetime();
        let task = new_test_task_handle("日時範囲外の延期shortcut対象").unwrap();
        let task_id = task.get_id().unwrap();
        let original_snapshot = task.snapshot().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut focused_task_id_opt = Some(task_id);
        let mut context = RuntimeDeferCommandContext {
            task_repository: &mut task_repository,
            free_time_manager: &mut FreeTimeManager::new(),
            focused_task_id_opt: &mut focused_task_id_opt,
            config: active_config(),
        };

        let actual = match shortcut {
            "next_morning" => context.defer_next_morning(),
            "next_week" => context.defer_next_week(),
            "five_years" => context.defer_five_years(),
            _ => unreachable!("test shortcut table must contain supported values"),
        };

        assert!(matches!(
            actual,
            Err(DeferCommandError::Application(
                ApplicationError::LogicalDateOutOfRange {
                    operation: "next_logical_date_start",
                    datetime,
                }
            )) if datetime == now
        ));
        assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
        assert_eq!(focused_task_id_opt, Some(task_id));
    }
}

#[test]
fn test_execute_defer_expression_曜日の論理日計算不能を情報付きerrorにして状態を変更しない() {
    let now = maximum_local_datetime();
    let task = new_test_task_handle("日時範囲外の曜日延期対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut focused_task_id_opt = Some(task_id);
    let mut context = RuntimeDeferCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut FreeTimeManager::new(),
        focused_task_id_opt: &mut focused_task_id_opt,
        config: active_config(),
    };

    let actual = context.defer_expression(&["月".to_string()]);

    assert!(matches!(
        actual,
        Err(DeferCommandError::Application(
            ApplicationError::LogicalDateOutOfRange {
                operation: "next_logical_date_start",
                datetime,
            }
        )) if datetime == now
    ));
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
}

#[test]
fn test_execute_defer_expression_mmddの日時errorを伝搬して状態を変更しない() {
    let now = maximum_local_datetime();
    let task = new_test_task_handle("日時範囲外のMMDD延期対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut focused_task_id_opt = Some(task_id);
    let stdout = TestWriter::new();
    let mut context = RuntimeDeferCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut FreeTimeManager::new(),
        focused_task_id_opt: &mut focused_task_id_opt,
        config: active_config(),
    };

    let actual = context.defer_expression(&["12/31".to_string()]);

    assert!(matches!(
        actual,
        Err(DeferCommandError::Application(
            ApplicationError::LogicalDateOutOfRange {
                operation: "upcoming_calendar_date",
                datetime,
            }
        )) if datetime == now
    ));
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert!(stdout.into_string().is_empty());
}

#[test]
fn test_execute_defer_expression_不正なcalendar時刻を変更せず拒否する() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let task = new_test_task_handle("不正calendar時刻の延期対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut focused_task_id_opt = Some(task_id);
    let stdout = TestWriter::new();
    let mut context = RuntimeDeferCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut FreeTimeManager::new(),
        focused_task_id_opt: &mut focused_task_id_opt,
        config: active_config(),
    };

    let actual = context.defer_expression(&["13:99".to_string()]);

    assert!(actual.is_ok());
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert!(stdout.into_string().is_empty());
}

#[test]
fn test_execute_defer_expression_同日と24時超過を現在calendar日基準で解釈する() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();

    for (value, expected) in [
        (
            "13:30",
            Local.with_ymd_and_hms(2026, 8, 14, 13, 30, 1).unwrap(),
        ),
        (
            "25:30",
            Local.with_ymd_and_hms(2026, 8, 15, 1, 30, 1).unwrap(),
        ),
    ] {
        let task = new_test_task_handle("時刻指定の延期対象").unwrap();
        let task_id = task.get_id().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut focused_task_id_opt = Some(task_id);
        let mut context = RuntimeDeferCommandContext {
            task_repository: &mut task_repository,
            free_time_manager: &mut FreeTimeManager::new(),
            focused_task_id_opt: &mut focused_task_id_opt,
            config: active_config(),
        };

        let actual = context.defer_expression(&[value.to_string()]);

        assert!(actual.is_ok());
        assert_eq!(task_repository.task.get_pending_until().unwrap(), expected);
        assert_eq!(focused_task_id_opt, None);
    }
}

#[test]
fn test_execute_defer_routine_翌朝計算不能を情報付きerrorにして親子とfocusを変更しない() {
    let orig_deadline = maximum_local_datetime();
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let parent = new_test_task_handle("反復routine親").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(18, 0, 0).unwrap()))
        .unwrap();
    let mut child_attr = new_test_task_attr("延期対象routine子");
    child_attr
        .set_deadline_time_opt(Some(orig_deadline))
        .unwrap();
    let child = parent.create_as_last_child(child_attr);
    let child_id = child.get_id().unwrap();
    let parent_snapshot = parent.snapshot().unwrap();
    let child_snapshot = child.snapshot().unwrap();
    let child_ids = parent
        .get_children()
        .unwrap()
        .into_iter()
        .map(|task| task.get_id().unwrap())
        .collect::<Vec<_>>();
    let mut task_repository = TestTaskRepository::new(parent.clone(), now);
    let mut focused_task_id_opt = Some(child_id);
    let mut context = RuntimeDeferCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut FreeTimeManager::new(),
        focused_task_id_opt: &mut focused_task_id_opt,
        config: active_config(),
    };

    let actual = context.defer_routine();

    assert_eq!(
        actual,
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "defer_routine_deadline",
            datetime: orig_deadline,
        })
    );
    assert_eq!(parent.snapshot().unwrap(), parent_snapshot);
    assert_eq!(child.snapshot().unwrap(), child_snapshot);
    assert_eq!(
        parent
            .get_children()
            .unwrap()
            .into_iter()
            .map(|task| task.get_id().unwrap())
            .collect::<Vec<_>>(),
        child_ids
    );
    assert_eq!(focused_task_id_opt, Some(child_id));
}

#[test]
fn test_execute_command_押はtodo対象を維持して操作時刻から祖先を段階的にpending化する() {
    let operation_now = test_task_time();
    let root = new_test_task_handle("押で4日後になる祖先").unwrap();
    let parent = root.create_as_last_child(new_test_task_attr("押で2日後になる親"));
    let focused = parent.create_as_last_child(new_test_task_attr("Todoの押対象"));
    root.set_orig_status(Status::Done).unwrap();
    parent.set_orig_status(Status::Pending).unwrap();
    parent
        .set_pending_until(operation_now + Duration::days(30))
        .unwrap();
    focused
        .set_start_time(operation_now + Duration::days(10))
        .unwrap();
    focused
        .set_deadline_time_opt(Some(operation_now + Duration::minutes(5)))
        .unwrap();
    focused.sync_clock(operation_now).unwrap();
    let focused_id = focused.get_id().unwrap();
    assert_eq!(focused.get_status().unwrap(), Status::Todo);
    let focused_before = focused.snapshot().unwrap();
    let parent_start_time = parent.get_start_time().unwrap();
    let root_start_time = root.get_start_time().unwrap();

    let result = execute_command_for_test(root.clone(), operation_now, Some(focused_id), "押 2");

    assert_eq!(result.output, "");
    assert_eq!(result.focused_task_id_opt, Some(focused_id));
    assert_eq!(focused.snapshot().unwrap(), focused_before);
    assert_eq!(focused.get_status().unwrap(), Status::Todo);
    assert_eq!(parent.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        parent.get_pending_until().unwrap(),
        operation_now + Duration::days(2)
    );
    assert_eq!(parent.get_start_time().unwrap(), parent_start_time);
    assert_eq!(root.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        root.get_pending_until().unwrap(),
        operation_now + Duration::days(4)
    );
    assert_eq!(root.get_start_time().unwrap(), root_start_time);
}

#[test]
fn test_runtime_defer_押はtodo対象の祖先を設定された曜日を飛ばしてpending化する() {
    for (operation_now, step_days, expected_parent, expected_root) in [
        (
            Local.with_ymd_and_hms(2026, 8, 21, 12, 0, 0).unwrap(),
            1,
            Local.with_ymd_and_hms(2026, 8, 24, 12, 0, 0).unwrap(),
            Local.with_ymd_and_hms(2026, 8, 25, 12, 0, 0).unwrap(),
        ),
        (
            Local.with_ymd_and_hms(2026, 8, 22, 12, 0, 0).unwrap(),
            0,
            Local.with_ymd_and_hms(2026, 8, 24, 12, 0, 0).unwrap(),
            Local.with_ymd_and_hms(2026, 8, 24, 12, 0, 0).unwrap(),
        ),
    ] {
        let root = new_test_task_handle("曜日skip後の祖先").unwrap();
        let parent = root.create_as_last_child(new_test_task_attr("曜日skip後の親"));
        let focused = parent.create_as_last_child(new_test_task_attr("曜日skipの押対象"));
        let focused_id = focused.get_id().unwrap();
        let focused_before = focused.snapshot().unwrap();
        let mut repository = TestTaskRepository::new(root, operation_now);
        let mut focused_task_id_opt = Some(focused_id);
        let mut config = active_config().clone();
        config.extrude_skip_weekdays = vec![chrono::Weekday::Sat, chrono::Weekday::Sun];
        let mut context = RuntimeDeferCommandContext {
            task_repository: &mut repository,
            free_time_manager: &mut FreeTimeManager::new(),
            focused_task_id_opt: &mut focused_task_id_opt,
            config: &config,
        };

        assert_eq!(context.extrude(Some(step_days)), Ok(()));

        assert_eq!(focused.snapshot().unwrap(), focused_before);
        assert_eq!(parent.get_pending_until().unwrap(), expected_parent);
        assert_eq!(repository.task.get_pending_until().unwrap(), expected_root);
        assert_eq!(focused_task_id_opt, Some(focused_id));
    }
}

#[test]
fn test_execute_command_押は親のないtodo対象を変更しない() {
    let operation_now = test_task_time();
    let focused = new_test_task_handle("親のないTodoの押対象").unwrap();
    let focused_id = focused.get_id().unwrap();
    let before = focused.snapshot().unwrap();

    let result = execute_command_for_test(
        focused.clone(),
        operation_now,
        Some(focused_id),
        "押 3",
    );

    assert_eq!(focused.snapshot().unwrap(), before);
    assert_eq!(result.focused_task_id_opt, Some(focused_id));
}

#[test]
fn test_execute_command_押は期限切れpendingの実効todo対象を維持して親だけをpending化する() {
    let operation_now = test_task_time();
    let root = new_test_task_handle("実効Todo対象の親").unwrap();
    let focused = root.create_as_last_child(new_test_task_attr("期限切れPendingの押対象"));
    focused
        .set_start_time(operation_now - Duration::days(2))
        .unwrap();
    focused.set_orig_status(Status::Pending).unwrap();
    focused
        .set_pending_until(operation_now - Duration::days(1))
        .unwrap();
    focused.sync_clock(operation_now).unwrap();
    let focused_id = focused.get_id().unwrap();
    assert_eq!(focused.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(focused.get_status().unwrap(), Status::Todo);
    let focused_before = focused.snapshot().unwrap();

    let result = execute_command_for_test(root.clone(), operation_now, Some(focused_id), "押 2");

    assert_eq!(focused.snapshot().unwrap(), focused_before);
    assert_eq!(root.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        root.get_pending_until().unwrap(),
        operation_now + Duration::days(2)
    );
    assert_eq!(result.focused_task_id_opt, Some(focused_id));
}

#[test]
fn test_execute_command_押はpending対象自身から従来の着手可能時刻を基準に延期する() {
    let operation_now = test_task_time();
    let root = new_test_task_handle("Pending対象の親").unwrap();
    let focused = root.create_as_last_child(new_test_task_attr("Pendingの押対象"));
    let focused_id = focused.get_id().unwrap();
    let first_pending_until = operation_now + Duration::days(3);
    focused.set_orig_status(Status::Pending).unwrap();
    focused.set_pending_until(first_pending_until).unwrap();

    let result = execute_command_for_test(
        root.clone(),
        operation_now,
        Some(focused_id),
        "押 2",
    );

    assert_eq!(focused.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(focused.get_pending_until().unwrap(), first_pending_until);
    assert_eq!(root.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        root.get_pending_until().unwrap(),
        first_pending_until + Duration::days(2)
    );
    assert_eq!(result.focused_task_id_opt, Some(focused_id));
}

#[test]
fn test_runtime_defer_押は日時加算不能なら祖先を部分更新しない() {
    let operation_now = maximum_local_datetime();
    let root = new_test_task_handle("日時上限の祖先").unwrap();
    let parent = root.create_as_last_child(new_test_task_attr("日時上限の親"));
    let focused = parent.create_as_last_child(new_test_task_attr("日時上限の押対象"));
    let focused_id = focused.get_id().unwrap();
    let before = root.snapshot().unwrap();
    let mut repository = TestTaskRepository::new(root.clone(), operation_now);
    let mut focused_task_id_opt = Some(focused_id);
    let mut context = RuntimeDeferCommandContext {
        task_repository: &mut repository,
        free_time_manager: &mut FreeTimeManager::new(),
        focused_task_id_opt: &mut focused_task_id_opt,
        config: active_config(),
    };

    assert_eq!(
        context.extrude(Some(1)),
        Err(ApplicationError::LogicalDateOutOfRange {
            operation: "extrude_pending_until",
            datetime: operation_now,
        })
    );
    assert_eq!(root.snapshot().unwrap(), before);
    assert_eq!(focused_task_id_opt, Some(focused_id));
}

#[test]
fn test_execute_command_押はdone対象と祖先を変更しない() {
    let operation_now = test_task_time();
    let root = new_test_task_handle("Done対象の親").unwrap();
    let focused = root.create_as_last_child(new_test_task_attr("Doneの押対象"));
    let focused_id = focused.get_id().unwrap();
    focused.set_orig_status(Status::Done).unwrap();
    let before = root.snapshot().unwrap();

    let result = execute_command_for_test(
        root.clone(),
        operation_now,
        Some(focused_id),
        "押 2",
    );

    assert_eq!(root.snapshot().unwrap(), before);
    assert_eq!(result.focused_task_id_opt, Some(focused_id));
}

#[test]
fn test_execute_defer_routine_親の反復間隔と任意deadline時刻で延期する() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let orig_deadline = Local.with_ymd_and_hms(2026, 8, 13, 10, 0, 0).unwrap();
    let orig_start = Local.with_ymd_and_hms(2026, 8, 10, 9, 0, 0).unwrap();
    let expected_start = Local.with_ymd_and_hms(2026, 8, 17, 9, 0, 0).unwrap();

    for (parent_deadline, expected_deadline) in [
        (
            Some(Local.with_ymd_and_hms(2026, 8, 20, 18, 0, 0).unwrap()),
            Local.with_ymd_and_hms(2026, 8, 20, 18, 0, 0).unwrap(),
        ),
        (
            Some(Local.with_ymd_and_hms(2026, 8, 21, 5, 0, 0).unwrap()),
            Local.with_ymd_and_hms(2026, 8, 21, 5, 0, 0).unwrap(),
        ),
        (None, Local.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap()),
    ] {
        let parent = new_test_task_handle("正常反復routine親").unwrap();
        parent.set_repetition_interval_days_opt(Some(7)).unwrap();
        parent
            .set_repetition_deadline_time_opt(Some(
                parent_deadline
                    .map(|deadline| deadline.time())
                    .unwrap_or_else(|| orig_deadline.time()),
            ))
            .unwrap();
        parent
            .set_repetition_start_time_opt(Some(orig_start.time()))
            .unwrap();
        if parent_deadline.is_none() {
            parent
                .set_repetition_deadline_time_opt(Some(orig_deadline.time()))
                .unwrap();
        }
        let mut child_attr = new_test_task_attr("正常延期routine子");
        child_attr
            .set_deadline_time_opt(Some(orig_deadline))
            .unwrap();
        child_attr.set_start_time(orig_start);
        child_attr.set_orig_status(Status::Pending);
        let child = parent.create_as_last_child(child_attr);
        let child_id = child.get_id().unwrap();
        let mut task_repository = TestTaskRepository::new(parent, now);
        let mut focused_task_id_opt = Some(child_id);
        let mut context = RuntimeDeferCommandContext {
            task_repository: &mut task_repository,
            free_time_manager: &mut FreeTimeManager::new(),
            focused_task_id_opt: &mut focused_task_id_opt,
            config: active_config(),
        };

        let actual = context.defer_routine();

        assert_eq!(actual, Ok(()));
        assert_eq!(
            child.get_deadline_time_opt().unwrap(),
            Some(expected_deadline)
        );
        assert_eq!(child.get_start_time().unwrap(), expected_start);
        assert_eq!(
            child.get_pending_until().unwrap(),
            try_logical_date_start(expected_start.date_naive()).unwrap()
        );
        assert_eq!(child.get_orig_status().unwrap(), Status::Pending);
        assert_eq!(focused_task_id_opt, None);
    }
}

#[test]
fn interactive_routine_deferは手動延期で次周期の空きを使う() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let start = Local.with_ymd_and_hms(2026, 8, 13, 7, 0, 0).unwrap();
    let deadline = Local.with_ymd_and_hms(2026, 8, 13, 10, 0, 0).unwrap();
    let next_start = Local.with_ymd_and_hms(2026, 8, 20, 7, 0, 0).unwrap();
    let next_deadline = Local.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap();
    let first_open = Local.with_ymd_and_hms(2026, 8, 20, 8, 0, 0).unwrap();
    let open_before_start = Local.with_ymd_and_hms(2026, 8, 20, 6, 55, 0).unwrap();

    for (command, busy_slots, expected) in [
        ("W", [("07:00", 60)], Some((first_open, Status::Pending))),
        (
            "W",
            [("06:00", 55)],
            Some((open_before_start, Status::Pending)),
        ),
        ("W", [("07:00", 180)], None),
        ("清", [("07:00", 180)], Some((start, Status::Todo))),
    ] {
        let directory = TestStorageDir::new();
        std::fs::create_dir_all(&directory.path).unwrap();
        let busy_time_slots_path = directory.path.join("busy_time_slots.yaml");
        std::fs::write(
            &busy_time_slots_path,
            crate::test_support::weekly_busy_time_slots_yaml(|_| &busy_slots),
        )
        .unwrap();
        let mut free_time_manager = FreeTimeManager::new();
        free_time_manager
            .load_busy_time_slots_from_file(busy_time_slots_path.to_str().unwrap())
            .unwrap();

        let parent = new_test_task_handle("反復タスク").unwrap();
        parent.set_repetition_interval_days_opt(Some(7)).unwrap();
        parent
            .set_repetition_start_time_opt(Some(start.time()))
            .unwrap();
        parent
            .set_repetition_deadline_time_opt(Some(deadline.time()))
            .unwrap();
        let mut occurrence = new_test_task_attr("延期対象回");
        occurrence.set_start_time(start);
        occurrence.set_deadline_time_opt(Some(deadline)).unwrap();
        occurrence.set_pending_until(start);
        let task_id = *occurrence.get_id();
        parent.create_as_last_child(occurrence);

        let storage_path = directory.path.to_str().unwrap();
        let mut repository = TaskRepository::new(storage_path);
        repository.reload_if_changed(now).unwrap();
        repository.start_new_project(parent).unwrap();
        repository.save().unwrap();
        let revision_before = repository.repository_revision().unwrap();
        let mut stdout = TestWriter::new_for_pipe();
        let mut focused_task_id_opt = Some(task_id);
        let mut last_focused_task_id_opt = Some(task_id);
        let mut focus_started_datetime = now;
        let mut focus_selection_mode = FocusSelectionMode::highest_priority();

        let outcome = handle_interactive_submit_at(
            &mut stdout,
            &mut repository,
            &mut free_time_manager,
            InteractiveRepositoryState {
                focused_task_id_opt: &mut focused_task_id_opt,
                last_focused_task_id_opt: &mut last_focused_task_id_opt,
                focus_started_datetime: &mut focus_started_datetime,
                focus_selection_mode: &mut focus_selection_mode,
                timer_sessions: None,
            },
            command,
            now,
        );

        assert!(matches!(
            outcome,
            InteractiveRepositoryEventOutcome::CommandExecuted(CommandKind::DeferRoutines, _)
        ));
        let mut reloaded = TaskRepository::new(storage_path);
        reloaded.reload_if_changed(now).unwrap();
        let task = reloaded.get_by_id(task_id).unwrap().unwrap();
        let output = stdout.into_string();
        if let Some((expected_pending_until, expected_status)) = expected {
            assert_ne!(reloaded.repository_revision(), Some(revision_before));
            assert_ne!(focused_task_id_opt, Some(task_id));
            assert_eq!(task.get_start_time().unwrap(), next_start);
            assert_eq!(task.get_deadline_time_opt().unwrap(), Some(next_deadline));
            assert_eq!(task.get_pending_until().unwrap(), expected_pending_until);
            assert_eq!(task.get_orig_status().unwrap(), expected_status);
            assert_eq!(
                task.first_available_time().unwrap(),
                next_start.max(expected_pending_until)
            );
            assert!(!output.contains("[Error]"), "{output}");
        } else {
            assert_eq!(reloaded.repository_revision(), Some(revision_before));
            assert_eq!(focused_task_id_opt, Some(task_id));
            assert_eq!(task.get_start_time().unwrap(), start);
            assert_eq!(task.get_deadline_time_opt().unwrap(), Some(deadline));
            assert_eq!(task.get_pending_until().unwrap(), start);
            assert_eq!(task.get_orig_status().unwrap(), Status::Todo);
            assert!(
                output.contains("invalid input for busy_time_slot"),
                "{output}"
            );
        }
    }
}

#[test]
fn test_execute_defer_routine_対象不成立ならtaskとfocusを変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();
    let deadline = Local.with_ymd_and_hms(2026, 8, 13, 10, 0, 0).unwrap();
    let assert_noop = |root: TaskHandle, focused_task_id_opt: Option<Uuid>| {
        let snapshot = root.snapshot().unwrap();
        let mut task_repository = TestTaskRepository::new(root.clone(), now);
        let mut actual_focus = focused_task_id_opt;
        let mut context = RuntimeDeferCommandContext {
            task_repository: &mut task_repository,
            free_time_manager: &mut FreeTimeManager::new(),
            focused_task_id_opt: &mut actual_focus,
            config: active_config(),
        };

        assert_eq!(context.defer_routine(), Ok(()));
        assert_eq!(root.snapshot().unwrap(), snapshot);
        assert_eq!(actual_focus, focused_task_id_opt);
    };

    let task = new_test_task_handle("focusなし").unwrap();
    assert_noop(task, None);

    let task = new_test_task_handle("未知focus").unwrap();
    assert_noop(task, Some(Uuid::new_v4()));

    let parent = new_test_task_handle("deadlineなしの親").unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    let child = parent.create_as_last_child(new_test_task_attr("deadlineなし"));
    assert_noop(parent, Some(child.get_id().unwrap()));

    let root = new_test_task_handle("親なし").unwrap();
    root.set_deadline_time_opt(Some(deadline)).unwrap();
    let root_id = root.get_id().unwrap();
    assert_noop(root, Some(root_id));

    let parent = new_test_task_handle("反復間隔なしの親").unwrap();
    let mut child_attr = new_test_task_attr("反復間隔なし");
    child_attr.set_deadline_time_opt(Some(deadline)).unwrap();
    let child = parent.create_as_last_child(child_attr);
    assert_noop(parent, Some(child.get_id().unwrap()));
}

#[test]
fn test_execute_deadline_翌朝計算不能を情報付きerrorにして状態を変更しない() {
    let now = maximum_local_datetime();
    let task = new_test_task_handle("日時範囲外のdeadline対象").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let actual = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        "〆 明",
    );

    assert!(matches!(
        actual,
        Err(CommandError::Application(
            ApplicationError::LogicalDateOutOfRange {
                operation: "next_logical_date_start",
                datetime,
            }
        )) if datetime == now
    ));
    assert_eq!(task_repository.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert!(stdout.into_string().is_empty());
}

#[test]
fn test_resolve_deadline_date_今は最大日時でも同じcalendar日を返す() {
    let now = maximum_local_datetime();
    let expected = now.format("%Y/%m/%d").to_string();

    assert!(matches!(
        resolve_deadline_date("今", now),
        Ok(actual) if actual == expected
    ));
}

#[test]
fn test_resolve_deadline_date_曜日の範囲外を曜日計算errorにする() {
    let now = maximum_local_datetime();

    assert!(matches!(
        resolve_deadline_date("月", now),
        Err(HandlerError::Application(
            ApplicationError::LogicalDateOutOfRange {
                operation: "deadline_weekday_date",
                datetime,
            }
        )) if datetime == now
    ));
}

#[test]
fn test_resolve_deadline_date_曜日は同じ曜日を7日後にする() {
    let now = Local.with_ymd_and_hms(2026, 8, 17, 12, 0, 0).unwrap();

    assert!(matches!(
        resolve_deadline_date("月", now),
        Ok(actual) if actual == "2026/08/24"
    ));
    assert!(matches!(
        resolve_deadline_date("火", now),
        Ok(actual) if actual == "2026/08/18"
    ));
}

#[test]
fn test_resolve_deadline_date_mmddは同日正午を過ぎても現在年を選ぶ() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 13, 0, 0).unwrap();

    assert!(matches!(
        resolve_deadline_date("8/14", now),
        Ok(actual) if actual == "2026/08/14"
    ));
}

#[test]
fn test_resolve_deadline_date_mmddは同日正午直前なら現在年を選ぶ() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 11, 59, 59).unwrap();

    assert!(matches!(
        resolve_deadline_date("8/14", now),
        Ok(actual) if actual == "2026/08/14"
    ));
}

#[test]
fn test_resolve_deadline_date_mmddは同日正午ちょうどなら現在年を選ぶ() {
    let now = Local.with_ymd_and_hms(2026, 8, 14, 12, 0, 0).unwrap();

    assert!(matches!(
        resolve_deadline_date("8/14", now),
        Ok(actual) if actual == "2026/08/14"
    ));
}

#[test]
fn test_resolve_deadline_date_mmddの翌年範囲外を情報付きerrorにする() {
    let now = maximum_local_datetime()
        .checked_add_signed(Duration::hours(1))
        .unwrap();

    assert!(matches!(
        resolve_deadline_date("12/30", now),
        Err(HandlerError::Application(
            ApplicationError::LogicalDateOutOfRange {
                operation: "deadline_calendar_date",
                datetime,
            }
        )) if datetime == now
    ));
}

#[test]
fn test_execute_finish_未完了の子があれば完了しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let parent_task = new_test_task_handle("親タスク").unwrap();
    parent_task.create_as_last_child(new_test_task_attr("未完了の子"));

    let result = execute_command_for_test(
        parent_task.clone(),
        now,
        Some(parent_task.get_id().unwrap()),
        "終 今",
    );

    assert_ne!(result.task.get_status().unwrap(), Status::Done);
    assert_eq!(result.task.get_end_time_opt().unwrap(), None);
    assert_eq!(
        result.focused_task_id_opt,
        Some(parent_task.get_id().unwrap())
    );
    assert!(result.output.contains("未完了の子"));
}

#[test]
fn test_execute_finish_未完了の子があれば不正引数でもtreeを表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let parent_task = new_test_task_handle("親タスク").unwrap();
    parent_task.create_as_last_child(new_test_task_attr("未完了の子"));

    let result = execute_command_for_test(
        parent_task.clone(),
        now,
        Some(parent_task.get_id().unwrap()),
        "終 invalid",
    );

    assert_ne!(result.task.get_status().unwrap(), Status::Done);
    assert_eq!(result.task.get_end_time_opt().unwrap(), None);
    assert_eq!(
        result.focused_task_id_opt,
        Some(parent_task.get_id().unwrap())
    );
    assert!(result.output.contains("未完了の子"));
}

#[test]
fn test_execute_finish_唯一の子を完了すると親へfocusする() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let parent_task = new_test_task_handle("親タスク").unwrap();
    let child_task = parent_task.create_as_last_child(new_test_task_attr("子タスク"));

    let result = execute_command_for_test(
        parent_task.clone(),
        now,
        Some(child_task.get_id().unwrap()),
        "終 今",
    );
    let finished_child = result
        .task
        .get_by_id(child_task.get_id().unwrap())
        .unwrap()
        .expect("finished child must remain in the fixture tree");

    assert_eq!(finished_child.get_status().unwrap(), Status::Done);
    assert_eq!(finished_child.get_end_time_opt().unwrap(), Some(now));
    assert_eq!(
        result.focused_task_id_opt,
        Some(parent_task.get_id().unwrap())
    );
}

#[test]
fn test_execute_finish_唯一の反復子から次回taskを生成したらfocusを解除する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let parent_task = new_test_task_handle("繰り返しtask").unwrap();
    parent_task
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let child_task = parent_task.create_as_last_child(new_test_task_attr("今回分"));
    let child_id = child_task.get_id().unwrap();

    let result = execute_command_for_test(parent_task, now, Some(child_id), "終 今");

    assert_eq!(result.focused_task_id_opt, None);
    assert_eq!(child_task.get_status().unwrap(), Status::Done);
    let children = result.task.get_children().unwrap();
    assert_eq!(children.len(), 2);
    assert_eq!(
        children
            .into_iter()
            .filter(|task| task.get_status().unwrap() != Status::Done)
            .count(),
        1
    );
}

#[test]
fn test_execute_finish_繰り返しtaskの見積もりを実績との差に応じて補正する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let cases = [(1_000, 900), (200, 500), (600, 600)];

    for (actual_work_seconds, expected_estimated_work_seconds) in cases {
        let parent_task = new_test_task_handle("繰り返しtask").unwrap();
        let _ = parent_task.set_repetition_interval_days_opt(Some(7));
        let _ = parent_task.set_estimated_work_seconds(600);
        let mut child_attr = new_test_task_attr("今回分");
        child_attr.set_actual_work_seconds(actual_work_seconds);
        let child_task = parent_task.create_as_last_child(child_attr);

        let result = execute_command_for_test(
            parent_task,
            now,
            Some(child_task.get_id().unwrap()),
            "終 今",
        );

        assert_eq!(
            result.task.get_estimated_work_seconds().unwrap(),
            expected_estimated_work_seconds
        );
    }
}

#[test]
fn test_execute_repetition_数値だけの名前は拒否して元taskを変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("既存タスク").unwrap();
    let _ = task.set_estimated_work_seconds(45 * 60);

    let result = execute_command_for_test(
        task.clone(),
        now,
        Some(task.get_id().unwrap()),
        "繰 123 10 1 09:00 10:00",
    );

    assert_eq!(result.task.get_estimated_work_seconds().unwrap(), 45 * 60);
    assert!(result
        .task
        .get_children()
        .expect("command result tree must be readable")
        .is_empty());
    assert_eq!(result.focused_task_id_opt, Some(task.get_id().unwrap()));
}

#[test]
fn test_execute_new_数値だけの名前は拒否して元taskを変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("既存タスク").unwrap();

    let result =
        execute_command_for_test(task.clone(), now, Some(task.get_id().unwrap()), "新 123 10");

    assert_eq!(result.task.get_id().unwrap(), task.get_id().unwrap());
    assert_eq!(result.task.get_name().unwrap(), "既存タスク");
    assert_eq!(result.focused_task_id_opt, Some(task.get_id().unwrap()));
}

#[test]
fn repetition_cliは間隔と論理日から実タスクを作る() {
    for (interval, offsets, period) in [
        (1, &[0, 1, 2, 3, 4, 5, 6][..], 7),
        (2, &[0, 2, 4][..], 7),
        (3, &[0, 3][..], 7),
        (7, &[0][..], 7),
        (8, &[0][..], 8),
    ] {
        for (hour, logical_day) in [(5, 10), (6, 11)] {
            let now = Local.with_ymd_and_hms(2026, 8, 11, hour, 0, 0).unwrap();
            let root = new_test_task_handle("作成先").unwrap();
            let root_id = root.get_id().unwrap();
            let result = execute_command_for_test(
                root, now, Some(root_id), &format!("繰 定期作業 15 {interval}"),
            );
            let parent = result.task.get_children().unwrap().remove(0);
            assert_eq!(result.focused_task_id_opt, Some(parent.get_id().unwrap()));
            assert_eq!(parent.get_repetition_interval_days_opt().unwrap(), Some(period));
            assert_eq!(parent.get_estimated_work_seconds().unwrap(), 900);
            assert_eq!(parent.get_deadline_time_opt().unwrap(), None);
            let children = parent.get_children().unwrap();
            assert_eq!(children.len(), offsets.len());
            for (child, offset) in children.iter().zip(offsets) {
                let day = logical_day + offset;
                assert_eq!(child.get_estimated_work_seconds().unwrap(), 900);
                assert!(!child.get_fixed_start().unwrap());
                assert_eq!(child.get_start_time().unwrap(),
                    Local.with_ymd_and_hms(2026, 8, day, 6, 0, 0).unwrap());
                assert_eq!(child.get_deadline_time_opt().unwrap(),
                    Local.with_ymd_and_hms(2026, 8, day + 1, 5, 59, 59).single());
            }
        }
    }
}

#[test]
fn duration_statistics_exclusion_cli_uses_exact_focus_duration_only_for_automatic_finish() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    for (command, elapsed_ms, actual_seconds, expected_statistics) in [
        ("終", 59_000, 300, (0, 0.0, 0.0)),
        ("終", 60_000, 360, (0, 0.0, 0.0)),
        ("終", 60_001, 360, (1, 360.0, 0.0)),
        ("終 今", 10_000, 300, (1, 300.0, 0.0)),
        ("終 11:59", 10_000, 300, (1, 300.0, 0.0)),
    ] {
        let parent = new_test_task_handle("繰り返し元").unwrap();
        parent.set_repetition_interval_days_opt(Some(1)).unwrap();
        let occurrence = parent.create_as_last_child(new_test_task_attr("今回"));
        occurrence.set_actual_work_seconds(300).unwrap();
        let result = execute_command_with_focus_started_for_test(
            parent,
            now,
            now - Duration::milliseconds(elapsed_ms),
            Some(occurrence.get_id().unwrap()),
            command,
        );
        assert_eq!(
            occurrence.get_status().unwrap(),
            Status::Done,
            "{}",
            result.output
        );
        assert_eq!(occurrence.get_actual_work_seconds().unwrap(), actual_seconds);
        assert_eq!(
            result.task.duration_statistics().unwrap().values(),
            expected_statistics,
            "{command} at {elapsed_ms} ms"
        );
    }
}

#[test]
fn repetition_cliは省略した締切を翌暦日に置く() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let root = new_test_task_handle("作成先").unwrap();
    let root_id = root.get_id().unwrap();
    let result = execute_command_for_test(root, now, Some(root_id), "repeat 定期作業 15 7 01:20");
    let parent = result.task.get_children().unwrap().remove(0);
    let child = parent.get_children().unwrap().remove(0);
    assert_eq!(child.get_start_time().unwrap(),
        Local.with_ymd_and_hms(2026, 8, 12, 1, 20, 0).unwrap());
    assert_eq!(child.get_deadline_time_opt().unwrap(),
        Local.with_ymd_and_hms(2026, 8, 12, 5, 59, 59).single());
    let completed = execute_command_for_test(
        result.task,
        now,
        Some(child.get_id().unwrap()),
        "終",
    );
    let parent = completed.task.get_children().unwrap().remove(0);
    let children = parent.get_children().unwrap();
    assert_eq!(children.len(), 2);
    assert_eq!(children[1].get_start_time().unwrap(),
        Local.with_ymd_and_hms(2026, 8, 19, 1, 20, 0).unwrap());
    assert_eq!(children[1].get_deadline_time_opt().unwrap(),
        Local.with_ymd_and_hms(2026, 8, 19, 5, 59, 59).single());

}

#[test]
fn repetition_cliは保存後も各初期回を予測し完了した回だけ次回を作る() {
    use crate::application::schedule_use_case::get_schedule;

    let storage = TestStorageDir::new();
    std::fs::create_dir_all(&storage.path).unwrap();
    let path = storage.path.to_str().unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 11, 8, 0, 0).unwrap();
    let mut repository = TaskRepository::new(path);
    repository.sync_clock(now).unwrap();
    let root = new_test_task_handle("作成先").unwrap();
    let mut focus = Some(root.get_id().unwrap());
    repository.start_new_project(root).unwrap();
    let mut free_time = TestFreeTimeManager::default();
    let mut output = TestWriter::new_for_pipe();
    execute(&mut output, &mut repository, &mut free_time, &mut focus, &now,
        "繰 定期作業 15 2 06:00:05 09:00:10").unwrap();
    repository.save().unwrap();

    let mut reloaded = TaskRepository::new(path);
    reloaded.sync_clock(now).unwrap();
    reloaded.load().unwrap();
    let parent = reloaded.get_by_id(focus.unwrap()).unwrap().unwrap();
    assert_eq!(parent.get_repetition_start_time_opt().unwrap(), NaiveTime::from_hms_opt(6, 0, 5));
    assert_eq!(parent.get_repetition_deadline_time_opt().unwrap(), NaiveTime::from_hms_opt(9, 0, 10));
    let children = parent.get_children().unwrap();
    assert_eq!(children.len(), 3);
    assert_eq!(children[0].get_start_time().unwrap(),
        Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 5).unwrap());
    let schedule = get_schedule(&reloaded).unwrap();
    for day in [18, 20, 22] {
        let deadline = Local.with_ymd_and_hms(2026, 8, day, 9, 0, 10).single();
        assert!(schedule.iter().any(|entry| entry.is_projected() && entry.task.deadline_time == deadline));
    }
    focus = Some(children[0].get_id().unwrap());
    execute(&mut output, &mut reloaded, &mut free_time, &mut focus, &now, "終").unwrap();
    let children = parent.get_children().unwrap();
    assert_eq!(children.len(), 4);
    assert_eq!(children[0].get_orig_status().unwrap(), Status::Done);
    assert_eq!(children[3].get_deadline_time_opt().unwrap(),
        Local.with_ymd_and_hms(2026, 8, 18, 9, 0, 10).single());
}

#[test]
fn repetition_cliは開始と締切の時を1桁で指定できる() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    for (command, start_second, deadline_second) in [
        ("繰 定期作業 15 7 1:00 5:00", 0, 0),
        ("repeat 定期作業 15 7 1:00:30 5:00:45", 30, 45),
    ] {
        let root = new_test_task_handle("作成先").unwrap();
        let root_id = root.get_id().unwrap();
        let result = execute_command_for_test(root, now, Some(root_id), command);
        let parents = result.task.get_children().unwrap();
        assert_eq!(parents.len(), 1, "{command}: {}", result.output);
        let child = parents[0].get_children().unwrap().remove(0);
        assert_eq!(
            child.get_start_time().unwrap(),
            Local.with_ymd_and_hms(2026, 8, 12, 1, 0, start_second).unwrap()
        );
        assert_eq!(
            child.get_deadline_time_opt().unwrap(),
            Local.with_ymd_and_hms(2026, 8, 12, 5, 0, deadline_second).single()
        );
        let expected_start = Local.with_ymd_and_hms(2026, 8, 19, 1, 0, start_second).unwrap();
        let expected_deadline = Local.with_ymd_and_hms(2026, 8, 19, 5, 0, deadline_second).unwrap();
        let repository = TestTaskRepository::new(result.task.clone(), now);
        let schedule = crate::application::schedule_use_case::get_schedule(&repository).unwrap();
        let projected = schedule.iter().find(|entry|
            entry.is_projected() && entry.task.deadline_time == Some(expected_deadline)
        ).unwrap();
        assert_eq!(projected.task.start_time, expected_start);

        let completed = execute_command_for_test(
            result.task, now, Some(child.get_id().unwrap()), "終",
        );
        let parent = completed.task.get_children().unwrap().remove(0);
        let next = parent.get_children().unwrap().remove(1);
        assert_eq!(next.get_start_time().unwrap(), expected_start);
        assert_eq!(next.get_deadline_time_opt().unwrap(), Some(expected_deadline));

    }
}

#[test]
fn repetition_cliは無効な入力やフォーカスなしでタスクを作らない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let root = new_test_task_handle("作成先").unwrap();
    let root_id = root.get_id().unwrap();
    let before = root.snapshot().unwrap();
    for (command, focus, diagnostic) in [
        ("繰 定期作業 15 0", Some(root_id), "repetition_interval_days"),
        ("繰 定期作業 15 -1", Some(root_id), "repetition_interval_days"),
        ("繰 定期作業 15 9223372036854775807", Some(root_id), "repetition_occurrence_date"),
        ("繰 定期作業 15 2 25:00", Some(root_id), "repetition_start_time"),
        ("繰 定期作業 15 2 1:0", Some(root_id), "repetition_start_time"),
        ("繰 定期作業 15 2 24:00", Some(root_id), "repetition_start_time"),
        ("繰 定期作業 15 2 06:00 1:00:60", Some(root_id), "repetition_deadline_time"),
        ("繰 定期作業 15 2 06:00 09:00:60", Some(root_id), "repetition_deadline_time"),
        ("繰 定期作業 15 2 10:00 09:00", Some(root_id), "repetition_deadline_time"),
        ("繰 定期作業 15 月 06:00 09:00", Some(root_id), "[開始時刻] [締切時刻]"),
        ("繰 定期作業 15 2", None, "フォーカス中のタスクがありません"),
    ] {
        let result = execute_command_for_test(root.clone(), now, focus, command);
        assert!(result.output.contains(diagnostic), "{command}: {}", result.output);
        assert_eq!(result.focused_task_id_opt, focus);
        assert_eq!(result.task.snapshot().unwrap(), before);
    }
}

#[test]
fn test_execute_repetition_不正な見積もりでは元taskを変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for estimated_work_minutes in ["-1", "9223372036854775807"] {
        let task = new_test_task_handle("既存タスク").unwrap();
        let _ = task.set_estimated_work_seconds(45 * 60);
        let command = format!("繰 反復 {estimated_work_minutes} 1 09:00 10:00");

        let result =
            execute_command_for_test(task.clone(), now, Some(task.get_id().unwrap()), &command);

        assert_eq!(result.task.get_estimated_work_seconds().unwrap(), 45 * 60);
        assert!(result
            .task
            .get_children()
            .expect("command result tree must be readable")
            .is_empty());
        assert_eq!(result.focused_task_id_opt, Some(task.get_id().unwrap()));
    }
}

#[test]
fn test_execute_estimate_見積もりを更新し不正値では維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("更新対象").unwrap();
    let task_id = task.get_id().unwrap();

    let updated = execute_command_for_test(task, now, Some(task_id), "予 45");
    assert_eq!(updated.task.get_estimated_work_seconds().unwrap(), 45 * 60);

    let unchanged = execute_command_for_test(updated.task, now, Some(task_id), "予 invalid");
    assert_eq!(
        unchanged.task.get_estimated_work_seconds().unwrap(),
        45 * 60
    );
}

#[test]
fn test_execute_estimate_不正値はfield付き入力エラーを表示して状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("更新対象").unwrap();
    let _ = task.set_estimated_work_seconds(45 * 60);
    let task_id = task.get_id().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "予 invalid");

    assert_eq!(result.task.get_estimated_work_seconds().unwrap(), 45 * 60);
    assert_eq!(result.focused_task_id_opt, Some(task_id));
    assert!(result
        .output
        .contains("[Error] 入力エラー: estimated_work_minutes:"));
}

#[test]
fn test_execute_actual_priority_work_typed値でtaskを更新する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("更新対象").unwrap();
    let task_id = task.get_id().unwrap();

    let actual = execute_command_for_test(task, now, Some(task_id), "実 20");
    assert_eq!(actual.task.get_actual_work_seconds().unwrap(), 20 * 60);

    let prioritized = execute_command_for_test(actual.task, now, Some(task_id), "重 7");
    assert_eq!(prioritized.task.get_priority().unwrap(), 7);

    let worked = execute_command_for_test(prioritized.task, now, Some(task_id), "働 5");
    assert_eq!(worked.task.get_actual_work_seconds().unwrap(), 25 * 60);
    assert_eq!(worked.focused_task_id_opt, None);
}

#[test]
fn test_execute_work_省略時はfocus開始からの完了済み秒数を加算する() {
    let operation_now = Local.with_ymd_and_hms(2026, 8, 11, 12, 1, 1).unwrap();

    for elapsed_seconds in [59, 60, 61] {
        let task = new_test_task_handle("更新対象").unwrap();
        task.set_actual_work_seconds(7).unwrap();
        let task_id = task.get_id().unwrap();

        let result = execute_command_with_focus_started_for_test(
            task,
            operation_now,
            operation_now - Duration::seconds(elapsed_seconds),
            Some(task_id),
            "働",
        );

        assert_eq!(
            result.task.get_actual_work_seconds().unwrap(),
            7 + elapsed_seconds
        );
        assert_eq!(result.focused_task_id_opt, None);
    }
}

#[test]
fn test_execute_work_明示分を秒へ変換して既存端数へ加算する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("更新対象").unwrap();
    task.set_actual_work_seconds(61).unwrap();
    let task_id = task.get_id().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "働 1");

    assert_eq!(result.task.get_actual_work_seconds().unwrap(), 121);
    assert_eq!(result.focused_task_id_opt, None);
}

#[test]
fn test_execute_work_slice_明示分は完了子へ記録し親の実績を保つ() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("作業単位").unwrap();
    task.set_estimated_work_seconds(30 * 60).unwrap();
    task.set_actual_work_seconds(5 * 60).unwrap();
    let task_id = task.get_id().unwrap();

    let result = execute_command_for_test(task, now, Some(task_id), "刻 15");
    let child = result.task.get_children().unwrap().remove(0);
    assert_eq!(result.task.get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(result.task.get_actual_work_seconds().unwrap(), 5 * 60);
    assert_eq!(child.get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(child.get_actual_work_seconds().unwrap(), 15 * 60);
    assert_eq!(child.get_status().unwrap(), Status::Done);
    assert_eq!(result.focused_task_id_opt, None);
}

#[test]
fn test_execute_work_slice_省略時の経過秒と失敗時のfocusを扱う() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 1, 1).unwrap();
    let task = new_test_task_handle("作業単位").unwrap();
    let task_id = task.get_id().unwrap();
    let result = execute_command_with_focus_started_for_test(
        task,
        now,
        now - Duration::seconds(61),
        Some(task_id),
        "slice",
    );
    assert_eq!(result.task.get_children().unwrap()[0].get_actual_work_seconds().unwrap(), 61);

    for command in ["刻 0", "刻 -1"] {
        let task = new_test_task_handle("作業単位").unwrap();
        let task_id = task.get_id().unwrap();
        let result = execute_command_for_test(task, now, Some(task_id), command);
        assert!(result.task.get_children().unwrap().is_empty());
        assert_eq!(result.focused_task_id_opt, Some(task_id));
    }
}

#[test]
fn test_execute_work_負数とoverflowはtaskとfocusを維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for command in ["働 -1".to_string(), format!("働 {}", i64::MAX)] {
        let task = new_test_task_handle("更新対象").unwrap();
        task.set_actual_work_seconds(61).unwrap();
        let task_id = task.get_id().unwrap();

        let result = execute_command_for_test(task, now, Some(task_id), &command);

        assert_eq!(result.task.get_actual_work_seconds().unwrap(), 61);
        assert_eq!(result.focused_task_id_opt, Some(task_id));
        assert!(result
            .output
            .contains("invalid input for additional_actual_work_seconds:"));
    }
}

#[test]
fn test_execute_work_時計後退はtaskとfocusを維持する() {
    let operation_now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("更新対象").unwrap();
    task.set_actual_work_seconds(61).unwrap();
    let task_id = task.get_id().unwrap();

    let result = execute_command_with_focus_started_for_test(
        task,
        operation_now,
        operation_now + Duration::seconds(1),
        Some(task_id),
        "働",
    );

    assert_eq!(result.task.get_actual_work_seconds().unwrap(), 61);
    assert_eq!(result.focused_task_id_opt, Some(task_id));
    assert!(result
        .output
        .contains("invalid input for additional_actual_work_seconds:"));
}

#[test]
fn test_execute_work_task未選択では入力値にかかわらずno_opにする() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("非選択task").unwrap();
    task.set_actual_work_seconds(61).unwrap();

    let result = execute_command_for_test(
        task,
        now,
        None,
        &format!("働 {}", i64::MAX),
    );

    assert_eq!(result.task.get_actual_work_seconds().unwrap(), 61);
    assert_eq!(result.focused_task_id_opt, None);
    assert!(result.output.is_empty());
}

#[test]
fn test_execute_actual_priority_work_不正値はfield付き入力エラーで状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    for command in ["実 invalid", "重 invalid", "働 invalid"] {
        let task = new_test_task_handle("更新対象").unwrap();
        let _ = task.set_actual_work_seconds(20 * 60);
        let _ = task.set_priority(7);
        let task_id = task.get_id().unwrap();

        let result = execute_command_for_test(task, now, Some(task_id), command);

        assert_eq!(result.task.get_actual_work_seconds().unwrap(), 20 * 60);
        assert_eq!(result.task.get_priority().unwrap(), 7);
        assert_eq!(result.focused_task_id_opt, Some(task_id));
        assert!(result.output.contains("[Error] 入力エラー:"));
    }
}

#[test]
fn test_execute_actual_work_overflowはfield付きerrorで状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    for command in [
        format!("実 {}", i64::MAX),
        format!("実 {}", i64::MIN),
        format!("働 {}", i64::MAX),
        format!("働 {}", i64::MIN),
    ] {
        let task = new_test_task_handle("更新対象").unwrap();
        let _ = task.set_actual_work_seconds(20 * 60);
        let task_id = task.get_id().unwrap();

        let result = execute_command_for_test(task, now, Some(task_id), &command);

        assert_eq!(result.task.get_actual_work_seconds().unwrap(), 20 * 60);
        assert_eq!(result.focused_task_id_opt, Some(task_id));
        let expected_field = if command.starts_with("働") {
            "additional_actual_work_seconds"
        } else {
            "actual_work_minutes"
        };
        assert!(result.output.contains(expected_field));
    }
}

#[test]
fn deadline_command_distinguishes_calendar_dates_and_logical_dates() {
    let now = Local.with_ymd_and_hms(2026, 9, 21, 13, 0, 0).unwrap();
    for (command, day, hour, minute, second) in [
        ("〆 9/21", 22, 5, 59, 59),
        ("〆 2026/9/21 23:59", 21, 23, 59, 0),
        ("〆 1:00 9/21", 21, 1, 0, 0),
        ("〆 9/21 1:00", 21, 1, 0, 0),
        ("〆 9/21 25:00", 22, 1, 0, 0),
        ("〆 25:00 9/21", 22, 1, 0, 0),
        ("〆 2026/9/21 01:00", 21, 1, 0, 0),
        ("〆 2026/9/21 25:00", 22, 1, 0, 0),
        ("〆 今日 1:00", 22, 1, 0, 0),
        ("〆 1:00", 22, 1, 0, 0),
        ("〆 明日 1:00", 23, 1, 0, 0),
        ("〆 火 1:00", 23, 1, 0, 0),
        ("〆 今日 00:00", 22, 0, 0, 0),
        ("〆 24:00 今日", 22, 0, 0, 0),
        ("〆 今日 05:59", 22, 5, 59, 0),
        ("〆 今日 29:59", 22, 5, 59, 0),
        ("〆 今日 06:00", 21, 6, 0, 0),
    ] {
        let task = new_test_task_handle("締切対象").unwrap();
        let task_id = task.get_id().unwrap();
        let result = execute_command_for_test(task, now, Some(task_id), command);
        assert_eq!(
            result.task.get_deadline_time_opt().unwrap(),
            Some(Local.with_ymd_and_hms(2026, 9, day, hour, minute, second).unwrap()),
            "{command}: {}",
            result.output
        );
    }
}

#[test]
fn deadline_command_selects_the_year_from_the_current_logical_date() {
    let now = Local.with_ymd_and_hms(2027, 1, 1, 2, 0, 0).unwrap();
    for (command, day, hour) in [
        ("〆 12/31 25:00", 1, 1),
        ("〆 1/2 05:00", 2, 5),
    ] {
        let task = new_test_task_handle("締切対象").unwrap();
        let task_id = task.get_id().unwrap();
        let result = execute_command_for_test(task, now, Some(task_id), command);
        assert_eq!(
            result.task.get_deadline_time_opt().unwrap(),
            Some(Local.with_ymd_and_hms(2027, 1, day, hour, 0, 0).unwrap()),
            "{command}"
        );
    }
}

#[test]
fn test_execute_deadline_締切を設定して解除する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("更新対象").unwrap();
    let task_id = task.get_id().unwrap();

    let updated = execute_command_for_test(task, now, Some(task_id), "〆 2026/08/20");
    assert_eq!(
        updated.task.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 8, 21, 5, 59, 59).unwrap())
    );

    let cleared = execute_command_for_test(updated.task, now, Some(task_id), "〆 消");
    assert_eq!(cleared.task.get_deadline_time_opt().unwrap(), None);

    let time_updated = execute_command_for_test(cleared.task, now, Some(task_id), "〆 14:30");
    assert_eq!(
        time_updated.task.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 8, 11, 14, 30, 0).unwrap())
    );

    let invalid = execute_command_for_test(time_updated.task, now, Some(task_id), "〆 invalid");
    assert_eq!(
        invalid.task.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 8, 11, 14, 30, 0).unwrap())
    );

    let today_task = new_test_task_handle("今日締切").unwrap();
    let today_task_id = today_task.get_id().unwrap();
    let today = execute_command_for_test(today_task, now, Some(today_task_id), "〆 今日");
    assert_eq!(
        today.task.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 8, 12, 5, 59, 59).unwrap())
    );

    let tomorrow_task = new_test_task_handle("明日締切").unwrap();
    let tomorrow_task_id = tomorrow_task.get_id().unwrap();
    let tomorrow = execute_command_for_test(tomorrow_task, now, Some(tomorrow_task_id), "〆 明日");
    assert_eq!(
        tomorrow.task.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 8, 13, 5, 59, 59).unwrap())
    );

    for command in ["〆 14:30 9/21", "〆 9/21 14:30"] {
        let task = new_test_task_handle("日時指定").unwrap();
        let task_id = task.get_id().unwrap();
        let result = execute_command_for_test(task, now, Some(task_id), command);
        assert_eq!(
            result.task.get_deadline_time_opt().unwrap(),
            Some(Local.with_ymd_and_hms(2026, 9, 21, 14, 30, 0).unwrap()),
            "command: {command}"
        );
    }

    let before_logical_day_boundary =
        Local.with_ymd_and_hms(2026, 8, 11, 2, 0, 0).unwrap();
    let task = new_test_task_handle("時刻指定").unwrap();
    let task_id = task.get_id().unwrap();
    let result = execute_command_for_test(
        task,
        before_logical_day_boundary,
        Some(task_id),
        "〆 14:30",
    );
    assert_eq!(
        result.task.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 8, 10, 14, 30, 0).unwrap())
    );

    let task = new_test_task_handle("logical date指定").unwrap();
    let task_id = task.get_id().unwrap();
    let result = execute_command_for_test(
        task,
        before_logical_day_boundary,
        Some(task_id),
        "〆 今日 14:30",
    );
    assert_eq!(
        result.task.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 8, 10, 14, 30, 0).unwrap())
    );
}

#[test]
fn interactive_deadlineは日付と時刻の両順序を製品経路で設定する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for command in ["〆 14:30 9/21", "〆 9/21 14:30"] {
        let task = new_test_task_handle("interactive日時指定").unwrap();
        let task_id = task.get_id().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let mut focus_selection_mode = FocusSelectionMode::highest_priority();
        let mut stdout = FlushTrackingWriter::successful(false);

        execute_interactive_command(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            &mut focus_selection_mode,
            None,
            now,
            command,
        )
        .unwrap();

        assert_eq!(
            task_repository.task.get_deadline_time_opt().unwrap(),
            Some(Local.with_ymd_and_hms(2026, 9, 21, 14, 30, 0).unwrap()),
            "command: {command}"
        );
    }
}

#[test]
fn test_execute_deadline_不正日時はfield付き入力エラーを表示して状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("更新対象").unwrap();
    let task_id = task.get_id().unwrap();
    let previous_deadline = Local.with_ymd_and_hms(2026, 8, 20, 23, 59, 59).unwrap();
    let _ = task.set_deadline_time_opt(Some(previous_deadline));

    let result = execute_command_for_test(task, now, Some(task_id), "〆 invalid");

    assert_eq!(
        result.task.get_deadline_time_opt().unwrap(),
        Some(previous_deadline)
    );
    assert!(result.output.contains("[Error] 入力エラー: deadline:"));

    for command in [
        "〆 13/40",
        "〆 25:99",
        "〆 今日 30:00",
        "〆 9/21 9/22",
        "〆 14:30 15:30",
        "〆 消 14:30",
        "〆 9/21 14:30 extra",
    ] {
        let result = execute_command_for_test(result.task.clone(), now, Some(task_id), command);
        assert_eq!(
            result.task.get_deadline_time_opt().unwrap(),
            Some(previous_deadline)
        );
        assert!(result.output.contains("コマンド: 〆"));
        assert!(result
            .output
            .contains("使い方: 〆 <日付または時刻> [時刻または日付]"));
    }
}

#[test]
fn test_execute_arrange_引数なしで更新前の見積もりの平均秒数に揃える() {
    let now = Local.with_ymd_and_hms(2026, 8, 3, 12, 0, 0).unwrap();
    for (estimates, expected) in [
        (vec![600, 900], 750),
        (vec![1, 2, 2], 1),
        (vec![61], 61),
        (vec![i64::MAX, i64::MAX - 2], i64::MAX - 1),
    ] {
        for command in ["揃", "arr", "arrange"] {
            let task = new_test_task_handle("平均対象の親").unwrap();
            task.set_repetition_interval_days_opt(Some(7)).unwrap();
            for &seconds in &estimates {
                let mut attr = new_test_task_attr("平均対象の子");
                attr.set_estimated_work_seconds(seconds);
                task.create_as_last_child(attr);
            }
            let task_id = task.get_id().unwrap();
            let result = execute_command_for_test(task, now, Some(task_id), command);
            assert!(!result.output.contains("[Error]"), "{}", result.output);
            for child in result.task.get_children().unwrap() {
                assert_eq!(child.get_estimated_work_seconds().unwrap(), expected,
                    "command: {command}, estimates: {estimates:?}");
            }
        }
    }
}

#[test]
fn test_execute_arrange_平均の計算と更新は未完了かつ非ゼロの直下の子だけを対象とする() {
    let now = Local.with_ymd_and_hms(2026, 8, 3, 12, 0, 0).unwrap();
    let task = new_test_task_handle("対象範囲の親").unwrap();
    task.set_repetition_interval_days_opt(Some(7)).unwrap();
    task.set_estimated_work_seconds(1800).unwrap();
    for (seconds, status) in [
        (600, Status::Todo),
        (900, Status::Pending),
        (0, Status::Todo),
        (300, Status::Done),
    ] {
        let mut attr = new_test_task_attr("対象範囲の子");
        attr.set_estimated_work_seconds(seconds);
        attr.set_orig_status(status);
        let child = task.create_as_last_child(attr);
        let mut grandchild = new_test_task_attr("対象外の孫");
        grandchild.set_estimated_work_seconds(3600);
        child.create_as_last_child(grandchild);
    }
    let task_id = task.get_id().unwrap();
    let result = execute_command_for_test(task, now, Some(task_id), "揃");
    assert!(!result.output.contains("[Error]"), "{}", result.output);
    assert_eq!(result.focused_task_id_opt, Some(task_id));
    assert_eq!(result.task.get_estimated_work_seconds().unwrap(), 1800);
    for (child, expected) in result.task.get_children().unwrap().iter().zip([750, 750, 0, 300]) {
        assert_eq!(child.get_estimated_work_seconds().unwrap(), expected);
        assert_eq!(child.get_children().unwrap()[0].get_estimated_work_seconds().unwrap(), 3600);
    }
}

#[test]
fn test_execute_arrange_対象なしまたは適用条件外では状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 3, 12, 0, 0).unwrap();
    for (repeating, focused, estimates) in [
        (true, true, vec![]),
        (true, true, vec![0, 0]),
        (false, true, vec![600, 900]),
        (true, false, vec![600, 900]),
    ] {
        let task = new_test_task_handle("適用条件の親").unwrap();
        if repeating {
            task.set_repetition_interval_days_opt(Some(7)).unwrap();
        }
        for seconds in estimates {
            let mut attr = new_test_task_attr("適用条件の子");
            attr.set_estimated_work_seconds(seconds);
            task.create_as_last_child(attr);
        }
        let mut done = new_test_task_attr("対象外の完了済み");
        done.set_estimated_work_seconds(300);
        done.set_orig_status(Status::Done);
        task.create_as_last_child(done);
        let focus = focused.then(|| task.get_id().unwrap());
        let before = task.snapshot().unwrap();
        let result = execute_command_for_test(task, now, focus, "揃");
        assert!(!result.output.contains("[Error]"), "{}", result.output);
        assert_eq!(result.task.snapshot().unwrap(), before);
        assert_eq!(result.focused_task_id_opt, focus);
    }
}

#[test]
fn test_execute_arrange_デフォルトで見積もり0と完了済みを維持する() {
    let task = execute_arrange_command("揃 15");
    let children = task
        .get_children()
        .expect("arrange result tree must be readable");

    assert_eq!(children[0].get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(children[1].get_estimated_work_seconds().unwrap(), 0);
    assert_eq!(children[2].get_estimated_work_seconds().unwrap(), 10 * 60);
}

#[test]
fn test_execute_arrange_全指定で見積もり0も変更し完了済みは維持する() {
    let task = execute_arrange_command("揃 15 全");
    let children = task
        .get_children()
        .expect("arrange result tree must be readable");

    assert_eq!(children[0].get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(children[1].get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(children[2].get_estimated_work_seconds().unwrap(), 10 * 60);
}

#[test]
fn test_execute_arrange_all指定は全指定と同じ挙動になる() {
    let task = execute_arrange_command("arr 15 all");
    let children = task
        .get_children()
        .expect("arrange result tree must be readable");

    assert_eq!(children[0].get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(children[1].get_estimated_work_seconds().unwrap(), 15 * 60);
    assert_eq!(children[2].get_estimated_work_seconds().unwrap(), 10 * 60);
}

#[test]
fn test_execute_arrange_未知のflagを拒否して状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 3, 12, 0, 0).unwrap();
    let task = new_test_task_handle("ルーチン").unwrap();
    let _ = task.set_repetition_interval_days_opt(Some(7));

    let mut estimated_child_attr = new_test_task_attr("不正flag対象");
    estimated_child_attr.set_estimated_work_seconds(5 * 60);
    task.create_as_last_child(estimated_child_attr);

    let task_id = task.get_id().unwrap();
    let original_snapshot = task.snapshot().unwrap();
    let result = execute_command_for_test(task, now, Some(task_id), "揃 15 unknown");

    assert_eq!(result.task.snapshot().unwrap(), original_snapshot);
    assert_eq!(result.focused_task_id_opt, Some(task_id));
    assert!(result.output.contains(
        "[Error] 入力エラー: includes_zero_estimate: 全またはallで指定してください (コマンド: 揃, 使い方: 揃 [<分> [全]])"
    ));
}

#[test]
fn test_execute_arrange_見積もり0分を受理する() {
    let task = execute_arrange_command("揃 0");
    let children = task
        .get_children()
        .expect("arrange result tree must be readable");

    assert_eq!(children[0].get_estimated_work_seconds().unwrap(), 0);
    assert_eq!(children[1].get_estimated_work_seconds().unwrap(), 0);
    assert_eq!(children[2].get_estimated_work_seconds().unwrap(), 10 * 60);
}

#[test]
fn test_execute_arrange_見積もり1439分を受理する() {
    let task = execute_arrange_command("揃 1439");
    let children = task
        .get_children()
        .expect("arrange result tree must be readable");

    assert_eq!(children[0].get_estimated_work_seconds().unwrap(), 1439 * 60);
    assert_eq!(children[1].get_estimated_work_seconds().unwrap(), 0);
    assert_eq!(children[2].get_estimated_work_seconds().unwrap(), 10 * 60);
}

#[test]
fn test_execute_arrange_見積もり1440分では変更しない() {
    let task = execute_arrange_command("揃 1440");
    let children = task
        .get_children()
        .expect("arrange result tree must be readable");

    assert_eq!(children[0].get_estimated_work_seconds().unwrap(), 5 * 60);
    assert_eq!(children[1].get_estimated_work_seconds().unwrap(), 0);
    assert_eq!(children[2].get_estimated_work_seconds().unwrap(), 10 * 60);
}

#[test]
fn test_execute_arrange_負の見積もりでは変更しない() {
    let task = execute_arrange_command("揃 -1");
    let children = task
        .get_children()
        .expect("arrange result tree must be readable");

    assert_eq!(children[0].get_estimated_work_seconds().unwrap(), 5 * 60);
    assert_eq!(children[1].get_estimated_work_seconds().unwrap(), 0);
    assert_eq!(children[2].get_estimated_work_seconds().unwrap(), 10 * 60);
}

#[test]
fn test_execute_sequential_接尾辞の前にハイフンを付ける() {
    let (task, focused_task_id_opt) = execute_sequential_command("連 鎖タスク 10 1 2 話");

    let children = task
        .get_children()
        .expect("sequential result tree must be readable");
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].get_name().unwrap(), "鎖タスク 2-話");

    let grand_children = children[0]
        .get_children()
        .expect("sequential result subtree must be readable");
    assert_eq!(grand_children.len(), 1);
    assert_eq!(grand_children[0].get_name().unwrap(), "鎖タスク 1-話");
    assert_eq!(
        focused_task_id_opt,
        Some(grand_children[0].get_id().unwrap())
    );
}

#[test]
fn test_execute_sequential_接尾辞なしではハイフンを付けない() {
    let (task, focused_task_id_opt) = execute_sequential_command("連 鎖タスク 10 1 2");

    let children = task
        .get_children()
        .expect("sequential result tree must be readable");
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].get_name().unwrap(), "鎖タスク 2");

    let grand_children = children[0]
        .get_children()
        .expect("sequential result subtree must be readable");
    assert_eq!(grand_children.len(), 1);
    assert_eq!(grand_children[0].get_name().unwrap(), "鎖タスク 1");
    assert_eq!(
        focused_task_id_opt,
        Some(grand_children[0].get_id().unwrap())
    );
}

#[test]
fn test_execute_finish_引数なしは実作業時間を自動加算して現在時刻で完了する() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 5, 0).unwrap();
    let focus_started_datetime = Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap();
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_actual_work_seconds(60);
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let _ = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        "終",
    );

    let actual = task_repository
        .get_by_id(task_id)
        .expect("fixture repository lookup must succeed")
        .expect("fixture task must exist");
    assert_eq!(actual.get_status().unwrap(), Status::Done);
    assert_eq!(actual.get_actual_work_seconds().unwrap(), 360);
    assert_eq!(actual.get_end_time_opt().unwrap(), Some(now));
}

#[test]
fn test_execute_finish_今は実作業時間を自動加算せず現在時刻で完了する() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 5, 0).unwrap();
    let focus_started_datetime = Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap();
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_actual_work_seconds(60);
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let _ = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        "終 今",
    );

    let actual = task_repository
        .get_by_id(task_id)
        .expect("fixture repository lookup must succeed")
        .expect("fixture task must exist");
    assert_eq!(actual.get_status().unwrap(), Status::Done);
    assert_eq!(actual.get_actual_work_seconds().unwrap(), 60);
    assert_eq!(actual.get_end_time_opt().unwrap(), Some(now));
}

#[test]
fn test_execute_finish_時刻指定は実作業時間を自動加算せず指定時刻で完了する() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 5, 0).unwrap();
    let focus_started_datetime = Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap();
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_actual_work_seconds(60);
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let _ = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        "終 14:30",
    );

    let actual = task_repository
        .get_by_id(task_id)
        .expect("fixture repository lookup must succeed")
        .expect("fixture task must exist");
    assert_eq!(actual.get_status().unwrap(), Status::Done);
    assert_eq!(actual.get_actual_work_seconds().unwrap(), 60);
    assert_eq!(
        actual.get_end_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 5, 17, 14, 30, 0).unwrap())
    );
}

#[test]
fn test_execute_finish_秒つき時刻指定は指定秒で完了する() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 5, 0).unwrap();
    let focus_started_datetime = Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap();
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_actual_work_seconds(60);
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let _ = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        "終 9:23:45 2026/7/4",
    );

    let actual = task_repository
        .get_by_id(task_id)
        .expect("fixture repository lookup must succeed")
        .expect("fixture task must exist");
    assert_eq!(actual.get_status().unwrap(), Status::Done);
    assert_eq!(actual.get_actual_work_seconds().unwrap(), 60);
    assert_eq!(
        actual.get_end_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 7, 4, 9, 23, 45).unwrap())
    );
}

#[test]
fn test_execute_finish_不正な引数では完了しない() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 5, 0).unwrap();
    let focus_started_datetime = Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap();
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_actual_work_seconds(60);
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let _ = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        "終 xxx",
    );

    let actual = task_repository
        .get_by_id(task_id)
        .expect("fixture repository lookup must succeed")
        .expect("fixture task must exist");
    assert_eq!(actual.get_status().unwrap(), Status::Todo);
    assert_eq!(actual.get_actual_work_seconds().unwrap(), 60);
    assert_eq!(actual.get_end_time_opt().unwrap(), None);
}

#[test]
fn test_execute_today_カテゴリ別の予定時間集計を表示する() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap();
    let focus_started_datetime = now;
    let task = new_test_task_handle("投資タスク").unwrap();
    let _ = task.set_project_category_opt(Some(ProjectCategory::Investment));
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_start_time(now);
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::with_free_minutes(30);
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let _ = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        "今",
    );

    let actual = String::from_utf8(stdout.buffer).unwrap();
    assert!(actual.contains(" 00 資 \x1b[38;5;208m投資タスク\x1b[39m"));
    assert!(actual.contains(
        "予定カテゴリ: 獲得 0.0時間(0% | 0%) / 維持 0.0時間(0% | 0%) / 回復 0.0時間(0% | 0%) / 投資 1.0時間(200% | 200%) / 消費 0.0時間(0% | 200%) / 未分類 0.0時間(0% | 200%)"
    ));
}

#[test]
fn test_execute_today_今を絞る全経路で負荷指標を表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("今の負荷指標用タスク").unwrap();
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);
    let expected_footer = concat!(
        "残り拘束時間は0.0時間です\n",
        "完了見込み日時は1.0時間後の2026/08/11 13:00:00です\n",
        "rep ρ = (1.00 + 0.00) / (1.00 + 0.00 + 11 + 30/60) = 0.08, Lq = 0.1\n",
        "one ρ = (1.00 + 0.00) / (1.00 + 0.00 + 11 + 30/60) = 0.08, Lq = 0.1\n",
        "\n",
    );

    for command in ["今", "today", "全 今", "尾", "尾 今"] {
        let actual = execute_calendar_command_for_test(command, now, task.clone(), 10 * 60);
        assert!(
            actual.ends_with(expected_footer),
            "{command} must end with today's load metrics: {actual}"
        );
    }

    let weekly = execute_calendar_command_for_test("全 週", now, task, 10 * 60);
    assert!(!weekly.contains("残り拘束時間は"), "{weekly}");
    assert!(!weekly.contains("rep ρ ="), "{weekly}");
}

#[test]
fn task_list_contextは製品fixtureからtyped_sequenceと実値を返す() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for (pattern, expected_primary) in [("今", "task-list"), ("暦", "calendar"), ("帯", "band")]
    {
        let task = new_test_task_handle("typed metrics製品fixture").unwrap();
        let _ = task.set_estimated_work_seconds(60 * 60);
        let _ = task.set_start_time(now);
        let _ = task.set_pending_until(now);
        let _ = task.set_orig_status(Status::Pending);
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::with_free_minutes(10 * 60);
        let mut focused_task_id_opt = None;

        let mut next_id = || Uuid::nil();
        let mut task_factory = TaskFactory::new(now, &mut next_id);
        let config = SchronuConfig::default();
        let display = RuntimeTaskTreeCommandContext {
            task_repository: &mut task_repository,
            free_time_manager: &mut free_time_manager,
            focused_task_id_opt: &mut focused_task_id_opt,
            task_factory: &mut task_factory,
            config: &config,
        }
        .show_task_list(Some(pattern), TaskListOrder::ScheduledStartDesc, false)
        .unwrap();

        let DisplayModel::Sequence(models) = display else {
            panic!("{pattern} must return a typed display sequence: {display:?}");
        };
        assert_eq!(models.len(), 2, "{pattern}: {models:?}");
        assert!(
            matches!(
                (&models[0], expected_primary),
                (DisplayModel::TaskList(_), "task-list")
                    | (DisplayModel::Calendar(_), "calendar")
                    | (DisplayModel::Band(_), "band")
            ),
            "{pattern}: {models:?}"
        );
        let DisplayModel::TaskListMetrics(metrics) = &models[1] else {
            panic!("{pattern} must append typed metrics: {models:?}");
        };
        assert_eq!(metrics.busy_minutes, 0, "{pattern}");
        assert_eq!(metrics.lambda_minutes, 60, "{pattern}");
        assert_eq!(
            metrics.estimated_finish_at,
            Local.with_ymd_and_hms(2026, 8, 11, 13, 0, 0).unwrap(),
            "{pattern}"
        );
        assert_eq!(metrics.non_repetitive_work_hours, 1.0, "{pattern}");
        assert_eq!(metrics.repetitive_work_hours, 0.0, "{pattern}");
        assert_eq!(metrics.free_hours, 11.5, "{pattern}");
        assert_eq!(metrics.rho, 0.08, "{pattern}");
        assert_eq!(metrics.non_repetitive_rho, 0.08, "{pattern}");
        assert_eq!(metrics.lq, Some(0.08 / 0.92), "{pattern}");
        assert_eq!(metrics.non_repetitive_lq, Some(0.08 / 0.92), "{pattern}");
    }
}

#[test]
fn calendarとbandはprojected回を総作業量と反復負荷へ反映する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let projected_date = now.date_naive() + Duration::days(3);
    let parent = new_test_task_handle("3日ごとの筋トレ").unwrap();
    parent.set_estimated_work_seconds(60 * 60).unwrap();
    parent.set_fixed_start(true).unwrap();
    parent
        .set_repetition_interval_days_opt(Some(3))
        .unwrap();
    parent
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(6, 0, 0).unwrap()))
        .unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(7, 0, 0).unwrap()))
        .unwrap();
    let current = parent.create_as_last_child(new_test_task_attr("今回の筋トレ"));
    current.set_start_time(now).unwrap();
    current
        .set_deadline_time_opt(Some(now + Duration::hours(1)))
        .unwrap();
    current.set_estimated_work_seconds(60 * 60).unwrap();
    current.set_fixed_start(true).unwrap();

    for pattern in ["暦", "帯"] {
        let mut task_repository = TestTaskRepository::new(parent.clone(), now);
        let mut free_time_manager = TestFreeTimeManager::with_free_minutes(60);
        let mut focused_task_id_opt = None;
        let mut next_id = || Uuid::nil();
        let mut task_factory = TaskFactory::new(now, &mut next_id);
        let config = SchronuConfig::default();
        let display = RuntimeTaskTreeCommandContext {
            task_repository: &mut task_repository,
            free_time_manager: &mut free_time_manager,
            focused_task_id_opt: &mut focused_task_id_opt,
            task_factory: &mut task_factory,
            config: &config,
        }
        .show_task_list(Some(pattern), TaskListOrder::ScheduledStartDesc, false)
        .unwrap();
        let DisplayModel::Sequence(models) = display else {
            panic!("{pattern}: expected sequence, got {display:?}");
        };

        match &models[0] {
            DisplayModel::Calendar(calendar) => {
                let row = calendar
                    .rows
                    .iter()
                    .find(|row| row.date == projected_date)
                    .unwrap();
                assert_eq!(row.task_count, 1);
                assert_eq!(row.free_time_diff_minutes, 0);
                assert_eq!(row.non_repetitive_free_minutes, 0);
                assert_eq!(row.deadline_diff_seconds, 0);
            }
            DisplayModel::Band(band) => {
                let row = band
                    .rows
                    .iter()
                    .find(|row| row.date == projected_date)
                    .unwrap();
                assert_eq!(row.durations.repetitive_seconds, 60 * 60);
                assert_eq!(row.durations.non_repetitive_seconds, 0);
            }
            other => panic!("{pattern}: unexpected display: {other:?}"),
        }
    }
}

#[test]
fn 全と名前日付filterはprojected回を固定幅10列のread_only行で表示しfocusを変えない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let parent = new_test_task_handle("3日ごとの筋トレ").unwrap();
    let parent_id = parent.get_id().unwrap();
    parent.set_estimated_work_seconds(60 * 60).unwrap();
    parent.set_priority(7).unwrap();
    parent
        .set_project_category_opt(Some(ProjectCategory::Recovery))
        .unwrap();
    parent
        .set_repetition_interval_days_opt(Some(3))
        .unwrap();
    parent
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(6, 0, 0).unwrap()))
        .unwrap();
    parent
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(7, 0, 0).unwrap()))
        .unwrap();
    let current = parent.create_as_last_child(new_test_task_attr("今回の筋トレ"));
    let current_id = current.get_id().unwrap();
    current.set_start_time(now).unwrap();
    current
        .set_deadline_time_opt(Some(now + Duration::hours(1)))
        .unwrap();
    current.set_estimated_work_seconds(60 * 60).unwrap();

    for (pattern, expected_recovery_hours) in [
        (None, "10.0"),
        (Some("3日ごとの筋トレ"), "9.0"),
        (Some("【繰】"), "10.0"),
        (Some("2026/08/14"), "1.0"),
    ] {
        let mut task_repository = TestTaskRepository::new(parent.clone(), now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(current_id);
        let mut next_id = || Uuid::nil();
        let mut task_factory = TaskFactory::new(now, &mut next_id);
        let config = SchronuConfig::default();
        let display = RuntimeTaskTreeCommandContext {
            task_repository: &mut task_repository,
            free_time_manager: &mut free_time_manager,
            focused_task_id_opt: &mut focused_task_id_opt,
            task_factory: &mut task_factory,
            config: &config,
        }
        .show_task_list(
            pattern,
            TaskListOrder::ScheduledStartDesc,
            pattern.is_some_and(|value| value.contains('/')),
        )
        .unwrap();
        let mut writer = TestWriter::new_for_pipe();
        render_display_model(&mut writer, &display).unwrap();
        let output = writer.into_string();

        assert!(!output.contains("occurrence_key="), "{pattern:?}: {output}");
        assert!(!output.contains("source_task_id="), "{pattern:?}: {output}");
        assert!(output.contains("3日ごとの筋トレ"), "{pattern:?}: {output}");
        assert!(
            output.contains(&format!("回復 {expected_recovery_hours}時間")),
            "{pattern:?}: {output}"
        );
        let projected_line = output
            .lines()
            .find(|line| line.contains("00000000-0000-0000-0000-000000000000"))
            .expect("projected row");
        let columns = projected_line.splitn(10, char::is_whitespace).collect::<Vec<_>>();
        assert_eq!(columns.len(), 10, "{pattern:?}: {projected_line}");
        assert_eq!(columns[0].len(), 4, "A列は4桁の連番");
        assert!(columns[0].chars().all(|character| character.is_ascii_digit()));
        assert_eq!(columns[1], "00000000-0000-0000-0000-000000000000");
        assert_eq!(columns[2], "!");
        assert_eq!(columns[3], "____-00:00");
        assert_eq!(columns[5], "0");
        assert_eq!(columns[6], "60");
        assert_eq!(columns[7], "07");
        assert_eq!(columns[8], "回");
        assert!(columns[9].contains("【繰】(3)3日ごとの筋トレ"));
        assert!(!projected_line
            .split_whitespace()
            .any(|field| field == parent_id.to_string()));
        assert_eq!(focused_task_id_opt, Some(current_id));
    }

    let mut task_repository = TestTaskRepository::new(parent, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(current_id);
    let mut next_id = || Uuid::nil();
    let mut task_factory = TaskFactory::new(now, &mut next_id);
    let config = SchronuConfig::default();
    let display = RuntimeTaskTreeCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut free_time_manager,
        focused_task_id_opt: &mut focused_task_id_opt,
        task_factory: &mut task_factory,
        config: &config,
    }
    .show_task_list(None, TaskListOrder::LowPriorityTail, false)
    .unwrap();
    let mut writer = TestWriter::new_for_pipe();
    render_display_model(&mut writer, &display).unwrap();

    assert!(!writer
        .into_string()
        .contains("00000000-0000-0000-0000-000000000000"));
    assert_eq!(focused_task_id_opt, Some(current_id));
}

#[test]
fn projected回の後の空き時間はprojected回の終了から数える() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let tomorrow = now + Duration::days(1);
    let root = new_test_task_handle("projected gap fixture").unwrap();
    root.set_estimated_work_seconds(0).unwrap();

    let recurring = root.create_as_last_child(new_test_task_attr("3日ごとの筋トレ"));
    recurring.set_estimated_work_seconds(60 * 60).unwrap();
    recurring.set_fixed_start(true).unwrap();
    recurring
        .set_repetition_interval_days_opt(Some(3))
        .unwrap();
    recurring
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(6, 0, 0).unwrap()))
        .unwrap();
    recurring
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(7, 0, 0).unwrap()))
        .unwrap();
    let completed = recurring.create_as_last_child(new_test_task_attr("前回の筋トレ"));
    completed.set_start_time(now - Duration::days(2)).unwrap();
    completed
        .set_deadline_time_opt(Some(now - Duration::days(2) + Duration::hours(1)))
        .unwrap();
    completed.set_estimated_work_seconds(60 * 60).unwrap();
    completed.set_orig_status(Status::Done).unwrap();

    let following = root.create_as_last_child(new_test_task_attr("projected後の実task"));
    following
        .set_start_time(tomorrow + Duration::hours(2))
        .unwrap();
    following
        .set_deadline_time_opt(Some(tomorrow + Duration::hours(3)))
        .unwrap();
    following.set_estimated_work_seconds(60 * 60).unwrap();
    following.set_fixed_start(true).unwrap();

    let result = execute_command_for_test(root, now, None, "全 明");

    assert!(
        result
            .output
            .contains("00000000-0000-0000-0000-000000000000"),
        "{}",
        result.output
    );
    assert!(result.output.contains("projected後の実task"), "{}", result.output);
    assert!(result.output.contains("60分間の空き時間"), "{}", result.output);
    assert!(!result.output.contains("1560分間の空き時間"), "{}", result.output);
}

#[test]
fn 実taskの前倒し表示と負荷は保留解除で早められる論理日数を使う() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    for (case, start_days, pending_minutes, other_side, is_leaf, blocker_day, expected) in [
        ("翌日まで保留", 0, Some(1440), false, true, None, "【前1】"),
        ("未来の開始日", 1, Some(4320), false, true, None, "【前2】"),
        ("過去の開始日", -3, Some(4320), false, true, None, "【前3】"),
        ("今日で下限", -3, None, false, true, None, ""),
        ("同日の保留", 0, Some(120), false, true, None, ""),
        ("06時の直前", 0, Some(1439), false, true, None, ""),
        ("相手待ち", 0, Some(1440), true, true, None, ""),
        ("非leaf", 0, Some(1440), false, false, None, ""),
        ("混雑だけの遅延", 0, None, false, true, Some(0), ""),
        (
            "保留後の混雑",
            0,
            Some(1440),
            false,
            true,
            Some(1),
            "【前1】",
        ),
    ] {
        let root = new_test_task_handle("前倒し判定fixture").unwrap();
        root.set_start_time(now).unwrap();
        root.set_estimated_work_seconds(0).unwrap();
        // 暦は最初の予定日の前倒し負荷を0にするため、当日の予定を確保する。
        if blocker_day != Some(0) {
            let anchor = add_scheduled_child_for_test(&root, "当日の固定予定", now, 1);
            anchor.set_fixed_start(true).unwrap();
        }
        let task = root.create_as_last_child(new_test_task_attr("判定対象"));
        let task_id = task.get_id().unwrap();
        let start = now + Duration::days(start_days);
        task.set_start_time(start).unwrap();
        task.set_estimated_work_seconds(60 * 60).unwrap();
        task.set_is_on_other_side(other_side).unwrap();
        if let Some(minutes) = pending_minutes {
            task.set_pending_until(now + Duration::minutes(minutes))
                .unwrap();
            task.set_orig_status(Status::Pending).unwrap();
        }
        if !is_leaf {
            let child = task.create_as_last_child(new_test_task_attr("依存先"));
            child.set_start_time(now).unwrap();
            child.set_estimated_work_seconds(0).unwrap();
        }
        if let Some(day) = blocker_day {
            let blocker = add_scheduled_child_for_test(
                &root,
                "翌日へ送る固定予定",
                now + Duration::days(day),
                24 * 60,
            );
            blocker.set_fixed_start(true).unwrap();
        }

        let mut repository = TestTaskRepository::new(root, now);
        let schedule = crate::application::schedule_use_case::get_schedule(&repository).unwrap();
        let scheduled = schedule
            .iter()
            .find(|row| row.actual_task_id() == Some(task_id))
            .unwrap();
        let available = std::cmp::max(
            std::cmp::max(start, now),
            now + Duration::minutes(pending_minutes.unwrap_or(0)),
        );
        assert_eq!(scheduled.first_available_time, available, "{case}");
        assert_eq!(scheduled.is_leaf(), is_leaf, "{case}");
        if blocker_day.is_some() {
            assert_eq!(
                scheduled.scheduled_start,
                available + Duration::days(1),
                "{case}"
            );
        }
        let scheduled_date =
            crate::application::daily_capacity::try_logical_date(scheduled.scheduled_start)
                .unwrap();
        let mut free_time_manager = TestFreeTimeManager::with_free_minutes(24 * 60);
        let mut focused_task_id_opt = None;
        let mut next_id = || Uuid::nil();
        let mut task_factory = TaskFactory::new(now, &mut next_id);
        let config = SchronuConfig::default();
        let mut context = RuntimeTaskTreeCommandContext {
            task_repository: &mut repository,
            free_time_manager: &mut free_time_manager,
            focused_task_id_opt: &mut focused_task_id_opt,
            task_factory: &mut task_factory,
            config: &config,
        };
        for pattern in [None, Some("暦")] {
            let display = context
                .show_task_list(pattern, TaskListOrder::ScheduledStartDesc, false)
                .unwrap();
            let DisplayModel::Sequence(models) = display else {
                panic!("expected sequence, got {display:?}");
            };
            if pattern.is_none() {
                let task_list = models
                    .iter()
                    .find_map(|model| match model {
                        DisplayModel::TaskList(list) => Some(list),
                        _ => None,
                    })
                    .expect("task list");
                let row = task_list
                    .rows
                    .iter()
                    .find_map(|row| match row {
                        super::renderer::TaskListRow::Task(row) if row.task_id == task_id => {
                            Some(row)
                        }
                        _ => None,
                    })
                    .expect("actual task row");
                let waiting = if other_side { "【待ち】" } else { "" };
                assert_eq!(row.task_name, format!("{expected}{waiting}判定対象"), "{case}");
            } else {
                let calendar = models
                    .iter()
                    .find_map(|model| match model {
                        DisplayModel::Calendar(calendar) => Some(calendar),
                        _ => None,
                    })
                    .expect("calendar");
                let row = calendar
                    .rows
                    .iter()
                    .find(|row| row.date == scheduled_date)
                    .expect("scheduled date");
                assert_eq!(
                    row.adjustable_work_seconds,
                    if expected.is_empty() { 0 } else { 60 * 60 },
                    "{case}"
                );
            }
        }
    }
}

#[test]
fn 開始可能日より後ろへ配置されたprojected回は調整可能負荷に数える() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let projected_available_at = now + Duration::days(3);
    let projected_scheduled_date = projected_available_at.date_naive() + Duration::days(1);
    let recurring = new_test_task_handle("3日ごとの筋トレ").unwrap();
    recurring.set_estimated_work_seconds(60 * 60).unwrap();
    recurring
        .set_repetition_interval_days_opt(Some(3))
        .unwrap();
    recurring
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(6, 0, 0).unwrap()))
        .unwrap();
    recurring
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(7, 0, 0).unwrap()))
        .unwrap();
    let current = recurring.create_as_last_child(new_test_task_attr("今回の筋トレ"));
    current.set_start_time(now).unwrap();
    current
        .set_deadline_time_opt(Some(now + Duration::hours(1)))
        .unwrap();
    current.set_estimated_work_seconds(4 * 24 * 60 * 60).unwrap();

    let mut task_repository = TestTaskRepository::new(recurring, now);
    let projected = crate::application::schedule_use_case::get_schedule(&task_repository)
        .unwrap()
        .into_iter()
        .find(|scheduled| scheduled.is_projected())
        .expect("projected occurrence");
    assert_eq!(projected.first_available_time, projected_available_at);
    assert_eq!(projected.scheduled_start.date_naive(), projected_scheduled_date);
    let mut free_time_manager = TestFreeTimeManager::with_free_minutes(60);
    let mut focused_task_id_opt = None;
    let mut next_id = || Uuid::nil();
    let mut task_factory = TaskFactory::new(now, &mut next_id);
    let config = SchronuConfig::default();
    let display = RuntimeTaskTreeCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut free_time_manager,
        focused_task_id_opt: &mut focused_task_id_opt,
        task_factory: &mut task_factory,
        config: &config,
    }
    .show_task_list(Some("暦"), TaskListOrder::ScheduledStartDesc, false)
    .unwrap();
    let DisplayModel::Sequence(models) = display else {
        panic!("expected sequence, got {display:?}");
    };
    let calendar = models
        .iter()
        .find_map(|model| match model {
            DisplayModel::Calendar(calendar) => Some(calendar),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected calendar, got {models:?}"));
    let projected_row = calendar
        .rows
        .iter()
        .find(|row| row.date == projected_scheduled_date)
        .expect("projected scheduled date");

    assert_eq!(projected_row.adjustable_work_seconds, 60 * 60);
}

#[test]
fn 同じ日に分割されたprojected回の調整可能見積は一回だけ数える() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let projected_available_at = now + Duration::days(3);
    let projected_scheduled_at = projected_available_at + Duration::days(1);
    let root = new_test_task_handle("projected split adjustable fixture").unwrap();
    root.set_estimated_work_seconds(0).unwrap();

    let recurring = root.create_as_last_child(new_test_task_attr("3日ごとの分割task"));
    recurring.set_estimated_work_seconds(60 * 60).unwrap();
    recurring
        .set_repetition_interval_days_opt(Some(3))
        .unwrap();
    recurring
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(6, 0, 0).unwrap()))
        .unwrap();
    recurring
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(7, 0, 0).unwrap()))
        .unwrap();
    let completed = recurring.create_as_last_child(new_test_task_attr("今回の分割task"));
    completed.set_start_time(now).unwrap();
    completed
        .set_deadline_time_opt(Some(now + Duration::hours(1)))
        .unwrap();
    completed.set_estimated_work_seconds(60 * 60).unwrap();
    completed.set_orig_status(Status::Done).unwrap();

    let overnight_blocker = add_scheduled_child_for_test(
        &root,
        "projectedを翌日へ送る固定予定",
        projected_available_at,
        24 * 60,
    );
    overnight_blocker.set_fixed_start(true).unwrap();
    let split_blocker = add_scheduled_child_for_test(
        &root,
        "projectedを分割する固定予定",
        projected_scheduled_at + Duration::minutes(30),
        30,
    );
    split_blocker.set_fixed_start(true).unwrap();

    let mut task_repository = TestTaskRepository::new(root, now);
    let projected_segments = crate::application::schedule_use_case::get_schedule(&task_repository)
        .unwrap()
        .into_iter()
        .filter(|scheduled| {
            scheduled.is_projected()
                && scheduled.scheduled_start.date_naive() == projected_scheduled_at.date_naive()
        })
        .collect::<Vec<_>>();
    assert_eq!(projected_segments.len(), 2, "{projected_segments:?}");

    let mut free_time_manager = TestFreeTimeManager::with_free_minutes(60);
    let mut focused_task_id_opt = None;
    let mut next_id = || Uuid::nil();
    let mut task_factory = TaskFactory::new(now, &mut next_id);
    let config = SchronuConfig::default();
    let display = RuntimeTaskTreeCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut free_time_manager,
        focused_task_id_opt: &mut focused_task_id_opt,
        task_factory: &mut task_factory,
        config: &config,
    }
    .show_task_list(Some("暦"), TaskListOrder::ScheduledStartDesc, false)
    .unwrap();
    let DisplayModel::Sequence(models) = display else {
        panic!("expected sequence, got {display:?}");
    };
    let calendar = models
        .iter()
        .find_map(|model| match model {
            DisplayModel::Calendar(calendar) => Some(calendar),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected calendar, got {models:?}"));
    let projected_row = calendar
        .rows
        .iter()
        .find(|row| row.date == projected_scheduled_at.date_naive())
        .expect("projected scheduled date");

    assert_eq!(projected_row.adjustable_work_seconds, 60 * 60);

    let display = RuntimeTaskTreeCommandContext {
        task_repository: &mut task_repository,
        free_time_manager: &mut free_time_manager,
        focused_task_id_opt: &mut focused_task_id_opt,
        task_factory: &mut task_factory,
        config: &config,
    }
    .show_task_list(None, TaskListOrder::ScheduledStartDesc, false)
    .unwrap();
    let DisplayModel::Sequence(models) = display else {
        panic!("expected sequence, got {display:?}");
    };
    let task_list = models
        .iter()
        .find_map(|model| match model {
            DisplayModel::TaskList(task_list) => Some(task_list),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected task list, got {models:?}"));
    let projected_rows = task_list
        .rows
        .iter()
        .filter_map(|row| match row {
            super::renderer::TaskListRow::Projected(projected)
                if projected.scheduled_start.date_naive()
                    == projected_scheduled_at.date_naive() =>
            {
                Some(projected)
            }
            _ => None,
        })
        .collect::<Vec<_>>();

    assert_eq!(projected_rows.len(), 2, "{projected_rows:?}");
    assert!(
        projected_rows.iter().all(|row| {
            row.task_name.starts_with("<30/60>【前1】【繰】(3)")
                && row.task_name.contains("3日ごとの分割task")
        }),
        "{projected_rows:?}"
    );
}

#[test]
fn test_execute_set_project_category_表示記号でカテゴリを設定する() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap();
    let focus_started_datetime = now;
    let task = new_test_task_handle("タスク").unwrap();
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let _ = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        "類 資",
    );

    let actual = task_repository
        .get_by_id(task_id)
        .expect("fixture repository lookup must succeed")
        .expect("fixture task must exist");
    assert_eq!(
        actual.get_project_category_opt().unwrap(),
        Some(ProjectCategory::Investment)
    );
}

#[test]
fn test_execute_set_project_category_英語aliasでカテゴリを設定する() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap();
    let focus_started_datetime = now;
    let task = new_test_task_handle("タスク").unwrap();
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let _ = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        "category earning",
    );

    let actual = task_repository
        .get_by_id(task_id)
        .expect("fixture repository lookup must succeed")
        .expect("fixture task must exist");
    assert_eq!(
        actual.get_project_category_opt().unwrap(),
        Some(ProjectCategory::Earning)
    );

    let _ = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        "cat 消",
    );

    let actual = task_repository
        .get_by_id(task_id)
        .expect("fixture repository lookup must succeed")
        .expect("fixture task must exist");
    assert_eq!(
        actual.get_project_category_opt().unwrap(),
        Some(ProjectCategory::Consumption)
    );
}

#[test]
fn test_execute_set_project_category_未分類に戻す() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap();
    let focus_started_datetime = now;
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_project_category_opt(Some(ProjectCategory::Investment));
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    for cmd in ["類 _", "類 none", "類 clear"] {
        let _ = task.set_project_category_opt(Some(ProjectCategory::Investment));

        let _ = execute(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &focus_started_datetime,
            cmd,
        );

        let actual = task_repository
            .get_by_id(task_id)
            .expect("fixture repository lookup must succeed")
            .expect("fixture task must exist");
        assert_eq!(actual.get_project_category_opt().unwrap(), None);
    }
}

#[test]
fn test_execute_set_project_category_不正カテゴリでは変更しない() {
    let now = Local.with_ymd_and_hms(2026, 5, 17, 12, 0, 0).unwrap();
    let focus_started_datetime = now;
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_project_category_opt(Some(ProjectCategory::Investment));
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let _ = execute(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        "類 invalid",
    );

    let actual = task_repository
        .get_by_id(task_id)
        .expect("fixture repository lookup must succeed")
        .expect("fixture task must exist");
    assert_eq!(
        actual.get_project_category_opt().unwrap(),
        Some(ProjectCategory::Investment)
    );
}

#[test]
fn test_execute_category_不正値はfield付き入力エラーを表示して状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("カテゴリ対象").unwrap();
    let task_id = task.get_id().unwrap();
    let _ = task.set_project_category_opt(Some(ProjectCategory::Investment));

    let result = execute_command_for_test(task, now, Some(task_id), "類 invalid");

    assert_eq!(
        result.task.get_project_category_opt().unwrap(),
        Some(ProjectCategory::Investment)
    );
    assert!(result.output.contains("[Error] 入力エラー: category:"));
}

#[test]
fn runtime外部ioとoutcome調停は共通境界に集約する() {
    let now = Local.with_ymd_and_hms(2026, 8, 23, 12, 0, 0).unwrap();
    let task = new_test_task_handle("外部要求の参照対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut focused_task_id_opt = Some(task_id);

    let open_command = parse_command("開", ParseMode::NonInteractive).unwrap();
    let mut open_outcome =
        super::handler::handle(&open_command).expect("open must be handler-owned");
    open_outcome.display = DisplayModel::Message {
        level: MessageLevel::Plain,
        text: "外部要求の前に表示".to_string(),
    };
    let mut flushed_output = FlushTrackingWriter::successful(false);
    apply_command_outcome(
        &mut flushed_output,
        &mut task_repository,
        &mut focused_task_id_opt,
        OutcomeApplicationMode::Flushed,
        open_outcome,
        active_config(),
        now,
    )
    .unwrap();

    assert_eq!(
        String::from_utf8(flushed_output.buffer).unwrap(),
        "外部要求の前に表示\n"
    );
    assert_eq!(task_repository.get_by_id_attempt_count.get(), 1);
    assert_eq!(flushed_output.flush_count, 1);

    let noop_command = parse_command("", ParseMode::NonInteractive).unwrap();
    let noop_outcome = super::handler::handle(&noop_command).expect("noop must be handler-owned");
    let mut noop_output = FlushTrackingWriter::successful(false);
    apply_command_outcome(
        &mut noop_output,
        &mut task_repository,
        &mut focused_task_id_opt,
        OutcomeApplicationMode::Flushed,
        noop_outcome,
        active_config(),
        now,
    )
    .unwrap();
    assert_eq!(noop_output.flush_count, 0);

    let focus_command = parse_command("高", ParseMode::Interactive).unwrap();
    let focus_outcome =
        super::handler::handle(&focus_command).expect("focus mode must be handler-owned");
    let mut focus_output = FlushTrackingWriter::successful(false);
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();
    focus_selection_mode.set_explicit(true);
    apply_command_outcome(
        &mut focus_output,
        &mut task_repository,
        &mut focused_task_id_opt,
        OutcomeApplicationMode::InteractiveUnflushed(&mut focus_selection_mode),
        focus_outcome,
        active_config(),
        now,
    )
    .unwrap();

    assert_eq!(
        String::from_utf8(focus_output.buffer).unwrap(),
        "フォーカス選択モード: 高\n"
    );
    assert_eq!(focus_selection_mode, FocusSelectionMode::highest_priority());
    assert_eq!(focused_task_id_opt, None);
    assert_eq!(focus_output.flush_count, 0);

    focused_task_id_opt = Some(task_id);
    let clear_command = parse_command("外", ParseMode::Interactive).unwrap();
    let clear_outcome =
        super::handler::handle(&clear_command).expect("unfocus must be handler-owned");
    let mut clear_output = FlushTrackingWriter::successful(false);
    let mut clear_selection_mode = FocusSelectionMode::lowest_priority(3);
    apply_command_outcome(
        &mut clear_output,
        &mut task_repository,
        &mut focused_task_id_opt,
        OutcomeApplicationMode::InteractiveUnflushed(&mut clear_selection_mode),
        clear_outcome,
        active_config(),
        now,
    )
    .unwrap();

    assert_eq!(
        clear_selection_mode,
        FocusSelectionMode::lowest_priority(3)
    );
    assert_eq!(focused_task_id_opt, None);
    assert_eq!(clear_output.flush_count, 0);

    focused_task_id_opt = Some(task_id);
    let low_command = parse_command("低 3", ParseMode::Interactive).unwrap();
    let low_outcome =
        super::handler::handle(&low_command).expect("low focus mode must be handler-owned");
    let mut low_output = FlushTrackingWriter::successful(false);
    let mut low_selection_mode = FocusSelectionMode::highest_priority();
    low_selection_mode.set_explicit(true);
    apply_command_outcome(
        &mut low_output,
        &mut task_repository,
        &mut focused_task_id_opt,
        OutcomeApplicationMode::InteractiveUnflushed(&mut low_selection_mode),
        low_outcome,
        active_config(),
        now,
    )
    .unwrap();

    assert_eq!(
        String::from_utf8(low_output.buffer).unwrap(),
        "フォーカス選択モード: 低 3\n"
    );
    assert_eq!(
        low_selection_mode,
        FocusSelectionMode::lowest_priority(3)
    );
    assert_eq!(focused_task_id_opt, None);
    assert_eq!(low_output.flush_count, 0);

    for (error_kind, expects_success) in [
        (std::io::ErrorKind::BrokenPipe, true),
        (std::io::ErrorKind::Other, false),
    ] {
        let task = new_test_task_handle("出力errorの対象").unwrap();
        let task_id = task.get_id().unwrap();
        let mut task_repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut focused_task_id_opt = Some(task_id);
        let parsed = parse_command("予 15", ParseMode::NonInteractive).unwrap();
        let mut output = FlushTrackingWriter::failing(error_kind);

        let result = execute_parsed(
            &mut output,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            &parsed,
            OutcomeApplicationMode::Flushed,
        );

        if expects_success {
            assert!(result.is_ok());
        } else {
            assert!(matches!(
                result,
                Err(CommandError::Output(error)) if error.kind() == std::io::ErrorKind::Other
            ));
        }
        assert_eq!(output.flush_count, 1);
    }
}

#[test]
fn external_requestは副作用なしでtyped_targetへ解決する() {
    let root = new_test_task_handle("root https://example.com/tasks/42").unwrap();
    let root_id = root.get_id().unwrap();
    let focused_task = root.create_as_last_child(new_test_task_attr("focused task"));
    let focused_task_opt = Some(focused_task);
    let config = SchronuConfig {
        obsidian_vault_name: "Work & Notes".to_string(),
        ..SchronuConfig::default()
    };
    let now = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();

    assert_eq!(
        resolve_external_request(
            ExternalRequest::OpenFocusedLink,
            &focused_task_opt,
            &config,
            now,
            now,
        )
        .unwrap(),
        Some(ResolvedExternalRequest::BrowserUrl(
            "https://example.com/tasks/42".to_string()
        ))
    );
    assert_eq!(
        resolve_external_request(
            ExternalRequest::OpenObsidianRootSearch,
            &focused_task_opt,
            &config,
            now,
            now,
        )
        .unwrap(),
        Some(ResolvedExternalRequest::ObsidianUrl(format!(
            "obsidian://search?vault=Work%20%26%20Notes&query={root_id}"
        )))
    );
}

#[test]
fn timer_shortcutは秒境界を丸めずurlへ渡す() {
    let task = new_test_task_handle("timer task").unwrap();
    task.set_estimated_work_seconds(901).unwrap();
    task.set_actual_work_seconds(182).unwrap();
    let task_id = task.get_id().unwrap();
    let focused_task_opt = Some(task);
    let started_at = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();

    for (elapsed_millis, seconds) in [
        (123_000, 596),
        (123_999, 596),
        (124_000, 595),
        (718_000, 1),
    ] {
        let now = started_at + Duration::milliseconds(elapsed_millis);
        assert_eq!(
            resolve_timer_shortcut(&focused_task_opt, started_at, now).unwrap(),
            ResolvedExternalRequest::TimerUrl { task_id, seconds }
        );
    }
}

#[test]
fn timer_shortcutは残り0秒以下またはfocusなしでは起動しない() {
    let task = new_test_task_handle("timer task").unwrap();
    task.set_estimated_work_seconds(901).unwrap();
    task.set_actual_work_seconds(182).unwrap();
    let started_at = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();

    for elapsed_seconds in [719, 720] {
        assert_eq!(
            resolve_timer_shortcut(
                &Some(task.clone()),
                started_at,
                started_at + Duration::seconds(elapsed_seconds),
            )
            .unwrap(),
            ResolvedExternalRequest::Message("見積もりの残り時間はありません"),
        );
    }
    assert_eq!(
        resolve_timer_shortcut(&None, started_at, started_at).unwrap(),
        ResolvedExternalRequest::Message("フォーカス中のタスクがありません"),
    );
}

#[test]
fn timer_shortcutのopen_commandはurlを単一引数にする() {
    let url = "shortcuts://run-shortcut?name=TimerForSchronu&input=text&text=596";
    let command = shortcut_open_command(url);
    assert_eq!(command.get_program(), std::ffi::OsStr::new("open"));
    assert_eq!(command.get_args().collect::<Vec<_>>(), vec![url]);
}

#[test]
fn timer_shortcutは同じtaskの予定終了時刻まで重複起動しない() {
    let task_id = Uuid::new_v4();
    let started_at = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();
    let mut timers = HashMap::new();
    let mut urls = Vec::new();
    for (now, expected) in [
        (started_at, TimerLaunchOutcome::Started),
        (started_at + Duration::milliseconds(595_999), TimerLaunchOutcome::AlreadyRunning),
        (started_at + Duration::seconds(596), TimerLaunchOutcome::Started),
    ] {
        assert_eq!(
            launch_timer_shortcut_for_session(&mut timers, task_id, 596, now, |url| {
                urls.push(url.to_string());
                Ok(now)
            })
            .unwrap(),
            expected
        );
    }
    assert_eq!(urls, vec![
        "shortcuts://run-shortcut?name=TimerForSchronu&input=text&text=596";
        2
    ]);
}

#[test]
fn timer_shortcutは別taskの実行中を案内し期限切れだけを除外する() {
    let started_at = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();
    let expired_id = Uuid::new_v4();
    let active_id = Uuid::new_v4();
    let next_id = Uuid::new_v4();
    let mut timers = HashMap::from([
        (expired_id, (started_at, 1)),
        (active_id, (started_at, 600)),
    ]);
    let mut launches = 0;
    assert_eq!(
        launch_timer_shortcut_for_session(
            &mut timers,
            next_id,
            596,
            started_at + Duration::seconds(2),
            |_| { launches += 1; Ok(started_at + Duration::seconds(2)) },
        ).unwrap(),
        TimerLaunchOutcome::StartedAlongsideAnother
    );
    assert_eq!(launches, 1);
    assert!(!timers.contains_key(&expired_id));
    assert!(timers.contains_key(&active_id));
    assert!(timers.contains_key(&next_id));
}

#[test]
fn timer_shortcutは起動失敗を記録しない() {
    let started_at = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();
    let task_id = Uuid::new_v4();
    let mut timers = HashMap::new();
    let result = launch_timer_shortcut_for_session(&mut timers, task_id, 596, started_at, |_| {
        Err(external_open_error("Shortcuts", std::io::Error::other("failed")))
    });
    assert!(result.is_err());
    assert!(!timers.contains_key(&task_id));
    assert_eq!(
        launch_timer_shortcut_for_session(&mut timers, task_id, 596, started_at, |_| Ok(started_at)).unwrap(),
        TimerLaunchOutcome::Started
    );
}

#[test]
fn timer_shortcutはopen成功後の時刻を予定終了の起点にする() {
    let before_open = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();
    let after_open = before_open + Duration::seconds(4);
    let task_id = Uuid::new_v4();
    let mut timers = HashMap::new();
    assert_eq!(
        launch_timer_shortcut_for_session(&mut timers, task_id, 596, before_open, |_| Ok(after_open)).unwrap(),
        TimerLaunchOutcome::Started
    );
    let mut launches = 0;
    assert_eq!(
        launch_timer_shortcut_for_session(
            &mut timers, task_id, 596, after_open + Duration::milliseconds(595_999),
            |_| { launches += 1; Ok(after_open) },
        ).unwrap(),
        TimerLaunchOutcome::AlreadyRunning
    );
    assert_eq!(launches, 0);
    assert_eq!(
        launch_timer_shortcut_for_session(
            &mut timers, task_id, 596, after_open + Duration::seconds(596),
            |_| { launches += 1; Ok(after_open + Duration::seconds(596)) },
        ).unwrap(),
        TimerLaunchOutcome::Started
    );
    assert_eq!(launches, 1);
}

#[test]
fn timer_commandは対話中の同一taskの重複起動を案内する() {
    let now = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();
    let task = new_test_task_handle("timer task").unwrap();
    task.set_estimated_work_seconds(901).unwrap();
    task.set_actual_work_seconds(182).unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(task, now);
    let mut focused_task_id_opt = Some(task_id);
    let mut selection = FocusSelectionMode::highest_priority();
    let mut timers = HashMap::from([(task_id, (now - Duration::seconds(1), 596))]);
    let parsed = parse_command("計", ParseMode::Interactive).unwrap();
    let outcome = super::handler::handle(&parsed).unwrap();
    let mut output = FlushTrackingWriter::successful(false);
    apply_command_outcome(
        &mut output,
        &mut repository,
        &mut focused_task_id_opt,
        OutcomeApplicationMode::InteractiveTimerFlushed(&mut selection, &mut timers),
        outcome,
        active_config(),
        now - Duration::seconds(123),
    ).unwrap();
    assert!(String::from_utf8(output.buffer).unwrap().contains("このタスクのタイマーは実行中です"));
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert_eq!(timers.len(), 1);
}

#[test]
fn timer_forgetは現在のtaskだけ消し次の起動を許す() {
    let now = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();
    let task = new_test_task_handle("timer task").unwrap();
    task.set_estimated_work_seconds(901).unwrap();
    task.set_actual_work_seconds(182).unwrap();
    let task_id = task.get_id().unwrap();
    let other_id = Uuid::new_v4();
    let mut repository = TestTaskRepository::new(task, now);
    let mut focus = Some(task_id);
    let mut selection = FocusSelectionMode::highest_priority();
    let mut timers = HashMap::from([
        (task_id, (now - Duration::seconds(1), 596)),
        (other_id, (now - Duration::seconds(1), 300)),
    ]);
    let command = parse_command("計 忘", ParseMode::Interactive).unwrap();
    let mut output = FlushTrackingWriter::successful(false);
    apply_command_outcome(
        &mut output,
        &mut repository,
        &mut focus,
        OutcomeApplicationMode::InteractiveTimerFlushed(&mut selection, &mut timers),
        super::handler::handle(&command).unwrap(),
        active_config(),
        now - Duration::seconds(123),
    ).unwrap();
    assert!(String::from_utf8(output.buffer).unwrap().contains("タイマー記録を忘れました"));
    assert!(!timers.contains_key(&task_id));
    assert!(timers.contains_key(&other_id));
    assert_eq!(focus, Some(task_id));
    assert_eq!(repository.task.get_actual_work_seconds().unwrap(), 182);

    let mut launched_url = String::new();
    assert_eq!(
        launch_timer_shortcut_for_session(&mut timers, task_id, 596, now, |url| {
            launched_url = url.to_string();
            Ok(now)
        }).unwrap(),
        TimerLaunchOutcome::StartedAlongsideAnother
    );
    assert!(launched_url.ends_with("text=596"));
}

#[test]
fn timer_forgetは記録なし期限切れfocusなし非対話を案内する() {
    let now = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();
    let task = new_test_task_handle("timer task").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(task, now);
    let mut selection = FocusSelectionMode::highest_priority();
    let mut timers = HashMap::from([(task_id, (now - Duration::seconds(10), 10))]);
    let command = parse_command("timer forget", ParseMode::Interactive).unwrap();
    let mut focus = Some(task_id);
    let mut output = FlushTrackingWriter::successful(false);
    apply_command_outcome(
        &mut output, &mut repository, &mut focus,
        OutcomeApplicationMode::InteractiveTimerFlushed(&mut selection, &mut timers),
        super::handler::handle(&command).unwrap(), active_config(), now,
    ).unwrap();
    assert!(String::from_utf8(output.buffer).unwrap().contains("消すタイマー記録がありません"));
    assert!(timers.is_empty());

    let mut no_record_output = FlushTrackingWriter::successful(false);
    apply_command_outcome(
        &mut no_record_output, &mut repository, &mut focus,
        OutcomeApplicationMode::InteractiveTimerFlushed(&mut selection, &mut timers),
        super::handler::handle(&command).unwrap(), active_config(), now,
    ).unwrap();
    assert!(String::from_utf8(no_record_output.buffer).unwrap().contains("消すタイマー記録がありません"));

    timers.insert(task_id, (now, 596));
    focus = None;
    let mut no_focus_output = FlushTrackingWriter::successful(false);
    apply_command_outcome(
        &mut no_focus_output, &mut repository, &mut focus,
        OutcomeApplicationMode::InteractiveTimerFlushed(&mut selection, &mut timers),
        super::handler::handle(&command).unwrap(), active_config(), now,
    ).unwrap();
    assert!(String::from_utf8(no_focus_output.buffer).unwrap().contains("フォーカス中のタスクがありません"));
    assert!(timers.contains_key(&task_id));

    let no_focus = execute_command_for_test(repository.task.clone(), now, None, "計 忘");
    assert!(no_focus.output.contains("フォーカス中のタスクがありません"));
    let noninteractive = execute_command_for_test(repository.task.clone(), now, Some(task_id), "timer forget");
    assert!(noninteractive.output.contains("対話中のタイマー記録はありません"));

    repository.task.set_estimated_work_seconds(901).unwrap();
    repository.task.set_actual_work_seconds(182).unwrap();
    assert_eq!(
        resolve_timer_shortcut(&Some(repository.task.clone()), now, now + Duration::seconds(719)).unwrap(),
        ResolvedExternalRequest::Message("見積もりの残り時間はありません")
    );
}

#[test]
fn timer_commandはfocusなしと残り0秒を案内しtaskを変更しない() {
    let now = Local.with_ymd_and_hms(2026, 9, 22, 12, 0, 0).unwrap();
    let task = new_test_task_handle("timer task").unwrap();
    task.set_estimated_work_seconds(901).unwrap();
    task.set_actual_work_seconds(182).unwrap();
    let task_id = task.get_id().unwrap();

    let no_focus = execute_command_for_test(task.clone(), now, None, "計");
    assert!(no_focus.output.contains("フォーカス中のタスクがありません"));
    assert_eq!(no_focus.focused_task_id_opt, None);

    let elapsed = execute_command_with_focus_started_for_test(
        task,
        now + Duration::seconds(719),
        now,
        Some(task_id),
        "timer",
    );
    assert!(elapsed.output.contains("見積もりの残り時間はありません"));
    assert_eq!(elapsed.focused_task_id_opt, Some(task_id));
    assert_eq!(elapsed.task.get_actual_work_seconds().unwrap(), 182);
}

#[test]
fn external_open_errorはtargetとsource_reason_chainを保持する() {
    let error = external_open_error("test-target", std::io::Error::other("test-reason"));

    assert_eq!(
        error.to_string(),
        "外部起動エラー (test-target): test-reason"
    );
    assert_eq!(
        std::error::Error::source(&error).map(ToString::to_string),
        Some("test-reason".to_string())
    );
}

#[test]
fn test_execute_flatten_過負荷日では葉より親を先に翌日へ延期する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(30 * 60);
    let _ = root.set_start_time(now);
    let _ = root.set_pending_until(now);
    let _ = root.set_orig_status(Status::Pending);
    let child = add_scheduled_child_for_test(&root, "着手可能な葉", now, 60);

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root.clone(),
        HashMap::from([(today, 60), (today + Duration::days(1), 60)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(root.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(today + Duration::days(1)).unwrap()
    );
    assert_eq!(
        result
            .task
            .get_by_id(child.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        now
    );
    assert!(result
        .output
        .contains(&format!("\t{}\t平テスト", root.get_id().unwrap())));
    assert!(result.output.contains("平: 1件 00:30"));
}

#[test]
fn test_execute_flatten_多階層ではrankが大きい親から延期する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(30 * 60);
    let _ = root.set_start_time(now);
    let _ = root.set_pending_until(now);
    let _ = root.set_orig_status(Status::Pending);
    let middle = add_scheduled_child_for_test(&root, "中間親", now, 30);
    add_scheduled_child_for_test(&middle, "葉", now, 60);

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root.clone(),
        HashMap::from([(today, 60), (today + Duration::days(1), 120)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(root.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(today + Duration::days(1)).unwrap()
    );
    assert_eq!(
        result
            .task
            .get_by_id(middle.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(today + Duration::days(1)).unwrap()
    );
    let root_position = result.output.find("\t平テスト\n").unwrap();
    let middle_position = result.output.find("\t中間親\n").unwrap();
    assert!(root_position < middle_position);
}

#[test]
fn test_execute_flatten_親だけで解消できなければ低優先度の葉も連鎖延期する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(30 * 60);
    let _ = root.set_start_time(now);
    let _ = root.set_pending_until(now);
    let _ = root.set_orig_status(Status::Pending);
    let high = add_scheduled_child_for_test(&root, "先に予定された葉", now, 45);
    let low =
        add_scheduled_child_for_test(&root, "後に予定された葉", now + Duration::minutes(45), 45);

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root.clone(),
        HashMap::from([
            (today, 60),
            (today + Duration::days(1), 30),
            (today + Duration::days(2), 90),
        ]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(root.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(today + Duration::days(2)).unwrap()
    );
    assert_eq!(
        result
            .task
            .get_by_id(low.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(today + Duration::days(2)).unwrap()
    );
    assert_eq!(
        result
            .task
            .get_by_id(high.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        now
    );
    assert_eq!(
        result
            .output
            .matches(&low.get_id().unwrap().to_string())
            .count(),
        1
    );
}

#[test]
fn test_execute_flatten_余裕日と100percentちょうどの日は変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();

    for command in ["平", "flatten", "flat"] {
        let root = new_test_task_handle("平テスト").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let target = add_scheduled_child_for_test(&root, "変更しない", now, 60);

        let result = execute_flatten_command_for_test(
            command,
            now,
            root,
            HashMap::from([(today, 60), (today + Duration::days(1), 60)]),
        );

        assert_eq!(
            result
                .task
                .get_by_id(target.get_id().unwrap())
                .unwrap()
                .get_pending_until()
                .unwrap(),
            now
        );
        assert_eq!(result.output, "[Info] 100%を超過している日はありません。\n");
    }
}

#[test]
fn test_execute_flatten_28日境界の超過を29日から34日を飛ばして35日後へ退避する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let boundary_date = today + Duration::days(28);
    let overflow_date = today + Duration::days(35);
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let boundary_start = try_logical_date_start(boundary_date).unwrap();
    let keeper = add_scheduled_child_for_test(&root, "境界に残す", boundary_start, 30);
    let first = add_scheduled_child_for_test(
        &root,
        "退避対象1",
        boundary_start + Duration::minutes(30),
        30,
    );
    let second = add_scheduled_child_for_test(
        &root,
        "退避対象2",
        boundary_start + Duration::minutes(60),
        30,
    );

    let result =
        execute_flatten_command_for_test("平", now, root, HashMap::from([(boundary_date, 30)]));

    assert_eq!(
        result
            .task
            .get_by_id(keeper.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(boundary_date).unwrap()
    );
    assert_eq!(
        result
            .task
            .get_by_id(first.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(overflow_date).unwrap()
    );
    assert_eq!(
        result
            .task
            .get_by_id(second.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(overflow_date).unwrap()
    );
    assert_eq!(
        result
            .output
            .matches(&format!("平\t{}\t{}\t00:30", boundary_date, overflow_date))
            .count(),
        2
    );
    assert!(result
        .output
        .contains("[Warn] 35日後の退避先は日次容量の上限を適用していません: 2件 01:00"));
}

#[test]
fn test_execute_flatten_日容量を超えるtaskだけでは解消不能として状態を変更しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let target = add_scheduled_child_for_test(&root, "大きすぎる", now, 90);

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 60), (today + Duration::days(1), 60)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(target.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        now
    );
    assert!(result.output.starts_with("平: 0件 00:00 (未解消1日)\n"));
    assert!(result
        .output
        .contains("[Warn] 平\t2026-08-13\t未解消 00:30"));
    assert!(result.output.contains("1日の最大容量を超える: 1件"));
    assert!(result
        .output
        .contains(&format!("{}\t大きすぎる", target.get_id().unwrap())));
    assert!(!result.output.contains("[Stop]"));
}

#[test]
fn test_execute_flatten_未解消の超過が1分未満でも切り上げて表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let target = add_scheduled_child_for_test(&root, "1秒超過", now, 60);
    let _ = target.set_estimated_work_seconds(60 * 60 + 1);

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 60), (today + Duration::days(1), 60)]),
    );

    assert!(result
        .output
        .contains("[Warn] 平\t2026-08-13\t未解消 00:01"));
}

#[test]
fn test_execute_flatten_日次終端後でも次の06時前のtaskは翌論理日へ延期する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let tomorrow = today + Duration::days(1);
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let target = add_scheduled_child_for_test(
        &root,
        "日次終端後",
        Local.with_ymd_and_hms(2026, 8, 14, 0, 55, 0).unwrap(),
        10,
    );

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 0), (tomorrow, 60)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(target.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(tomorrow).unwrap()
    );
    assert!(result.output.contains("平: 1件 00:10"));
    assert!(result.output.contains(&format!(
        "平\t{}\t{}\t00:10",
        today, tomorrow
    )));
}

#[test]
fn test_execute_flatten_15分以下fragmentを避けたtaskを丸ごと翌論理日へ延期する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let tomorrow = today + Duration::days(1);
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let target = add_scheduled_child_for_test(
        &root,
        "日次終端前後",
        Local.with_ymd_and_hms(2026, 8, 14, 0, 20, 0).unwrap(),
        20,
    );
    let fixed = add_scheduled_child_for_test(
        &root,
        "日次終端の固定予定",
        Local.with_ymd_and_hms(2026, 8, 14, 0, 30, 0).unwrap(),
        10,
    );
    let _ = fixed.set_deadline_time_opt(Some(
        Local.with_ymd_and_hms(2026, 8, 14, 0, 45, 0).unwrap(),
    ));
    let schedule_repository = TestTaskRepository::new(root.clone(), now);
    let target_segments = crate::application::schedule_use_case::get_schedule(
        &schedule_repository,
    )
    .unwrap()
    .into_iter()
    .filter(|scheduled| scheduled.actual_task_id() == Some(target.get_id().unwrap()))
    .map(|scheduled| (scheduled.scheduled_start, scheduled.scheduled_end))
    .collect::<Vec<_>>();

    assert_eq!(
        target_segments,
        vec![(
            Local.with_ymd_and_hms(2026, 8, 14, 0, 40, 0).unwrap(),
            Local.with_ymd_and_hms(2026, 8, 14, 1, 0, 0).unwrap(),
        )]
    );

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 10), (tomorrow, 60)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(target.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(tomorrow).unwrap()
    );
    assert_eq!(
        result
            .task
            .get_by_id(fixed.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        Local.with_ymd_and_hms(2026, 8, 14, 0, 30, 0).unwrap()
    );
    assert!(result.output.contains("平: 1件 00:20"));
}

#[test]
fn test_execute_flatten_論理日境界をまたぐtaskは延期しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let target = add_scheduled_child_for_test(&root, "境界をまたぐ", now, 25 * 60);

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 60), (today + Duration::days(1), 26 * 60)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(target.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        now
    );
    assert!(result.output.contains("論理日境界をまたぐ: 1件"));
    assert!(result
        .output
        .contains(&format!("{}\t境界をまたぐ", target.get_id().unwrap())));
}

#[test]
fn test_execute_flatten_論理日境界をまたぐtaskの容量を各論理日へ配賦する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let target = add_scheduled_child_for_test(&root, "日境界をまたぐ", now, 25 * 60);

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 24 * 60), (today + Duration::days(1), 26 * 60)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(target.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        now
    );
    assert_eq!(result.output, "[Info] 100%を超過している日はありません。\n");
}

#[test]
fn test_execute_flatten_日跨ぎtaskを翌論理日の未解消理由へ関連付ける() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let tomorrow = today + Duration::days(1);
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let target = add_scheduled_child_for_test(&root, "日境界をまたぐ", now, 25 * 60);

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 24 * 60), (tomorrow, 0)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(target.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        now
    );
    assert!(result.output.starts_with("平: 0件 00:00 (未解消1日)\n"));
    assert!(result
        .output
        .contains(&format!("[Warn] 平\t{}\t未解消 01:00", tomorrow)));
    assert!(result.output.contains("論理日境界をまたぐ: 1件"));
    assert!(result
        .output
        .contains(&format!("{}\t日境界をまたぐ", target.get_id().unwrap())));
}

#[test]
fn test_execute_flatten_終了時刻が期限と等しいtaskは延期できる() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let _ = root.set_deadline_time_opt(Some(
        try_logical_date_start(today + Duration::days(1)).unwrap() + Duration::minutes(30),
    ));
    let target = add_scheduled_child_for_test(&root, "期限ちょうど", now, 30);

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 15), (today + Duration::days(1), 30)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(target.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(today + Duration::days(1)).unwrap()
    );
}

#[test]
fn test_execute_flatten_延期対象自身の期限補正で翌日06時を維持できなければ延期しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let target = add_scheduled_child_for_test(&root, "平日を表すダミータスク(8/21)", now, 30);
    let _ = target.set_deadline_time_opt(Some(
        try_logical_date_start(today + Duration::days(1)).unwrap() + Duration::minutes(30),
    ));

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 15), (today + Duration::days(1), 30)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(target.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        now
    );
    assert!(result
        .output
        .contains("自身の期限により翌日06:00を維持できない: 1件"));
    assert!(result.output.contains(&format!(
        "{}\t平日を表すダミータスク(8/21)",
        target.get_id().unwrap()
    )));
}

#[test]
fn test_execute_flatten_待機taskと残作業0を延期候補から除外する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let movable = add_scheduled_child_for_test(&root, "移動対象", now, 30);
    let waiting = add_scheduled_child_for_test(&root, "待機", now, 30);
    let _ = waiting.set_is_on_other_side(true);
    let zero = add_scheduled_child_for_test(&root, "残作業0", now, 0);

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 30), (today + Duration::days(1), 30)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(movable.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(today + Duration::days(1)).unwrap()
    );
    for unchanged in [waiting.get_id().unwrap(), zero.get_id().unwrap()] {
        assert_eq!(
            result
                .task
                .get_by_id(unchanged)
                .unwrap()
                .get_pending_until()
                .unwrap(),
            now
        );
    }
}

#[test]
fn test_execute_flatten_35日後への退避で親の期限を超えるなら未解消として残す() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let boundary_date = today + Duration::days(28);
    let root = new_test_task_handle("期限のある親").unwrap();
    let _ = root.set_estimated_work_seconds(30 * 60);
    let _ = root.set_start_time(try_logical_date_start(boundary_date).unwrap());
    let _ = root.set_pending_until(try_logical_date_start(boundary_date).unwrap());
    let _ = root.set_orig_status(Status::Pending);
    let _ = root.set_deadline_time_opt(Some(
        try_logical_date_start(today + Duration::days(35)).unwrap(),
    ));
    let child = add_scheduled_child_for_test(
        &root,
        "境界の葉",
        try_logical_date_start(boundary_date).unwrap(),
        60,
    );

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root.clone(),
        HashMap::from([(boundary_date, 60)]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(root.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(boundary_date).unwrap()
    );
    assert_eq!(
        result
            .task
            .get_by_id(child.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(boundary_date).unwrap()
    );
    assert!(result.output.contains("平: 0件 00:00 (未解消1日)"));
    assert!(result
        .output
        .contains("仮延期によって関連taskの期限を超える: 1件"));
    assert!(!result.output.contains("[Stop]"));
}

#[test]
fn test_execute_flatten_延期不能日を飛ばして翌日以降の平坦化を保存する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let blocked = add_scheduled_child_for_test(&root, "今日の固定負荷", now, 90);
    let tomorrow_start = try_logical_date_start(today + Duration::days(1)).unwrap();
    let tomorrow_first = add_scheduled_child_for_test(&root, "翌日の先行", tomorrow_start, 30);
    let tomorrow_late = add_scheduled_child_for_test(
        &root,
        "翌日の延期対象",
        tomorrow_start + Duration::minutes(30),
        30,
    );

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([
            (today, 60),
            (today + Duration::days(1), 30),
            (today + Duration::days(2), 30),
        ]),
    );

    assert_eq!(
        result
            .task
            .get_by_id(blocked.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        now
    );
    assert_eq!(
        result
            .task
            .get_by_id(tomorrow_first.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        tomorrow_start
    );
    assert_eq!(
        result
            .task
            .get_by_id(tomorrow_late.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(today + Duration::days(2)).unwrap()
    );
    assert!(result.output.contains("平: 1件 00:30 (未解消1日)"));
    assert_eq!(result.output.matches("[Warn] 平\t2026-08-13").count(), 1);
}

#[test]
fn test_execute_flatten_未解消理由を固定順で表示して同じtaskを重複計上しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let waiting = add_scheduled_child_for_test(&root, "待機かつ大きすぎる", now, 90);
    let _ = waiting.set_is_on_other_side(true);
    let own_deadline = add_scheduled_child_for_test(&root, "自身に期限", now, 30);
    let _ = own_deadline.set_deadline_time_opt(Some(
        try_logical_date_start(today + Duration::days(1)).unwrap() + Duration::minutes(30),
    ));

    let result = execute_flatten_command_for_test(
        "平",
        now,
        root,
        HashMap::from([(today, 60), (today + Duration::days(1), 60)]),
    );

    let waiting_reason = result.output.find("相手待ち: 1件").unwrap();
    let deadline_reason = result
        .output
        .find("自身の期限により翌日06:00を維持できない: 1件")
        .unwrap();
    assert!(waiting_reason < deadline_reason);
    assert_eq!(
        result
            .output
            .matches(&waiting.get_id().unwrap().to_string())
            .count(),
        1
    );
    assert!(!result.output.contains("1日の最大容量を超える:"));
}

#[test]
fn test_execute_flatten_28日目は延期可能分を35日目へ退避して固定負荷を未解消にする() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let boundary_date = today + Duration::days(28);
    let overflow_date = today + Duration::days(35);
    let boundary_start = try_logical_date_start(boundary_date).unwrap();
    let root = new_test_task_handle("平テスト").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let waiting = add_scheduled_child_for_test(&root, "境界の待機", boundary_start, 30);
    let _ = waiting.set_is_on_other_side(true);
    let movable = add_scheduled_child_for_test(
        &root,
        "35日目へ退避",
        boundary_start + Duration::minutes(30),
        30,
    );
    let deadline = add_scheduled_child_for_test(
        &root,
        "境界期限",
        boundary_start + Duration::minutes(60),
        30,
    );
    let _ = deadline.set_deadline_time_opt(Some(boundary_start + Duration::hours(18)));

    let result =
        execute_flatten_command_for_test("平", now, root, HashMap::from([(boundary_date, 30)]));

    assert_eq!(
        result
            .task
            .get_by_id(movable.get_id().unwrap())
            .unwrap()
            .get_pending_until()
            .unwrap(),
        try_logical_date_start(overflow_date).unwrap()
    );
    assert!(result.output.contains("平: 1件 00:30 (未解消1日)"));
    assert!(result
        .output
        .contains("[Warn] 35日後の退避先は日次容量の上限を適用していません: 1件 00:30"));
    assert!(result
        .output
        .contains(&format!("[Warn] 平\t{}\t未解消 00:30", boundary_date)));
}

#[test]
fn test_execute_flatten_各aliasで未解消日を飛ばして後続を延期する() {
    let now = Local.with_ymd_and_hms(2026, 8, 13, 6, 0, 0).unwrap();
    let today = now.date_naive();

    for command in ["平", "flatten", "flat"] {
        let root = new_test_task_handle("平テスト").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        add_scheduled_child_for_test(&root, "固定負荷", now, 90);
        let tomorrow = try_logical_date_start(today + Duration::days(1)).unwrap();
        add_scheduled_child_for_test(&root, "翌日の先行", tomorrow, 30);
        let movable = add_scheduled_child_for_test(
            &root,
            "翌日の延期対象",
            tomorrow + Duration::minutes(30),
            30,
        );

        let result = execute_flatten_command_for_test(
            command,
            now,
            root,
            HashMap::from([
                (today, 60),
                (today + Duration::days(1), 30),
                (today + Duration::days(2), 30),
            ]),
        );

        assert_eq!(
            result
                .task
                .get_by_id(movable.get_id().unwrap())
                .unwrap()
                .get_pending_until()
                .unwrap(),
            try_logical_date_start(today + Duration::days(2)).unwrap()
        );
        assert!(result.output.contains("平: 1件 00:30 (未解消1日)"));
    }
}

#[test]
fn test_execute_calendar_現行出力を固定する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("暦出力固定用タスク").unwrap();
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);

    let actual = execute_calendar_command_for_test("暦", now, task.clone(), 10 * 60);
    let expected = concat!(
        "2026-08-11(火)\t10.0時間\t-9時間00分     \t-0.90\t-6時間00分\t-06時間00分\t-10時間00分\t-1.00\t-09時間00分\t 10時間00分\t-0.90\t01[タスク]\n",
        "日          \t空          \t空差      \t空差比\t余差    \t余差累    \t〆差      \t〆差比\t空差累    \t単発余暇\t空差累比\tタスク数\n",
        "\n",
        "今のタスクが片付く日付: 4160日後の2037-12-31\n",
        "最大の累積時間: -09時間00分 (2026-08-11), 最大のrhoの差: -1.00 (1900-01-01), 次にタスクを積める日付: 0日後の2026-08-11 (-6時間00分)\n",
        "\n",
        "[Info] 順調です。突発タスクに対応したり1日の終わり際にタスクを新しく積んだりする余裕があります。ひとまずは脇道に逸れずに予定の遂行をしてください。\n",
        "\n",
        "残り拘束時間は0.0時間です\n",
        "完了見込み日時は1.0時間後の2026/08/11 13:00:00です\n",
        "rep ρ = (1.00 + 0.00) / (1.00 + 0.00 + 11 + 30/60) = 0.08, Lq = 0.1\n",
        "one ρ = (1.00 + 0.00) / (1.00 + 0.00 + 11 + 30/60) = 0.08, Lq = 0.1\n",
        "\n",
    );

    assert_eq!(actual, expected);

    let english_alias = execute_calendar_command_for_test("cal", now, task, 10 * 60);
    assert_eq!(english_alias, expected);
}

#[test]
fn test_execute_calendarとband_今日の終了予定超過量と確認commandを表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let expected = "[Crit] 【今日の】終了予定時刻を0時間08分超過します。【ただちに】`尾`で候補を確認し、予定を減らすか明日以降へ延期してください。";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("今日の容量超過fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let task = add_scheduled_child_for_test(&root, "今日68分", now, 68);
        task.set_fixed_start(true).unwrap();

        let actual = execute_calendar_command_for_test(command, now, root, 60);

        assert!(actual.contains(expected), "{command}: {actual}");
    }
}

#[test]
fn test_execute_calendarとband_明日の終了予定超過量と確認commandを表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let tomorrow = now + Duration::days(1);
    let expected = "[Warn] 【明日の】終了予定時刻を1時間44分超過します。【今日中に】`尾 明`で候補を確認し、予定を減らすかあさって以降へ延期してください。";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("明日の容量超過fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let today = add_scheduled_child_for_test(&root, "今日1分", now, 1);
        today.set_fixed_start(true).unwrap();
        let task = add_scheduled_child_for_test(&root, "明日164分", tomorrow, 164);
        task.set_fixed_start(true).unwrap();

        let actual = execute_calendar_command_for_test(command, now, root, 60);

        assert!(actual.contains(expected), "{command}: {actual}");
    }
}

#[test]
fn test_execute_calendarとband_週次容量超過の日数と最初の日と最大値を表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let expected = "[Warn] 【7日以内の】終了予定時刻を超過する日が3日あります。最初の超過日: 2026-08-13, 最大超過: 2時間00分。【近々】`尾 週`で候補を確認し、予定を減らすか7日後以降へ延期してください。";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("週次容量超過fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        for (days, minutes) in [(0, 30), (1, 30), (2, 180), (3, 30), (4, 30)] {
            let start = now + Duration::days(days);
            let task = add_scheduled_child_for_test(
                &root,
                &format!("{days}日後{minutes}分"),
                start,
                minutes,
            );
            task.set_fixed_start(true).unwrap();
        }

        let actual = execute_calendar_command_for_test(command, now, root, 60);

        assert!(actual.contains(expected), "{command}: {actual}");
    }
}

#[test]
fn test_execute_calendarとband_週次容量の1秒超過を1分へ切り上げて警告する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let two_days_later = now + Duration::days(2);
    let expected = "[Warn] 【7日以内の】終了予定時刻を超過する日が1日あります。最初の超過日: 2026-08-13, 最大超過: 0時間01分。【近々】`尾 週`で候補を確認し、予定を減らすか7日後以降へ延期してください。";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("週次容量秒精度fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let task =
            add_scheduled_child_for_test(&root, "2日後60分01秒", two_days_later, 60);
        task.set_estimated_work_seconds(60 * 60 + 1).unwrap();
        task.set_fixed_start(true).unwrap();

        let actual = execute_calendar_command_for_test(command, now, root, 60);

        assert!(actual.contains(expected), "{command}: {actual}");
    }
}

#[test]
fn test_execute_calendarとband_分割taskの調整可能時間をsegment単位で週次容量へ反映する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let tomorrow = now + Duration::days(1);
    let expected = "[Warn] 【7日以内の】終了予定時刻を超過する日が1日あります。最初の超過日: 2026-08-13, 最大超過: 0時間30分。【近々】`尾 週`で候補を確認し、予定を減らすか7日後以降へ延期してください。";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("分割task容量fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let today_task = add_scheduled_child_for_test(&root, "今日1分", now, 1);
        today_task.set_fixed_start(true).unwrap();

        let target = add_scheduled_child_for_test(&root, "複数日に跨る分割対象", now, 180);
        target.set_pending_until(tomorrow).unwrap();
        let target_id = target.get_id().unwrap();

        let overnight_blocker = add_scheduled_child_for_test(
            &root,
            "翌日からの固定予定",
            tomorrow + Duration::hours(1),
            23 * 60,
        );
        overnight_blocker.set_fixed_start(true).unwrap();
        let second_blocker = add_scheduled_child_for_test(
            &root,
            "2日後の固定予定",
            tomorrow + Duration::days(1) + Duration::hours(1),
            60,
        );
        second_blocker.set_fixed_start(true).unwrap();

        let repository = TestTaskRepository::new(root.clone(), now);
        let segment_work_seconds =
            crate::application::schedule_use_case::get_schedule(&repository)
                .unwrap()
                .into_iter()
                .filter(|scheduled| scheduled.actual_task_id() == Some(target_id))
                .map(|scheduled| scheduled.scheduled_work_seconds)
                .collect::<Vec<_>>();
        assert_eq!(segment_work_seconds, [60 * 60, 60 * 60, 60 * 60]);

        let actual = execute_calendar_command_by_date_for_test(
            command,
            now,
            root,
            HashMap::from([
                (today, 0),
                (today + Duration::days(1), 1_590),
                (today + Duration::days(2), 30),
                (today + Duration::days(3), 60),
                (today + Duration::days(4), 60),
                (today + Duration::days(5), 60),
                (today + Duration::days(6), 60),
            ]),
        );

        assert!(actual.contains(expected), "{command}: {actual}");
    }
}

#[test]
fn test_execute_calendarとband_空白日の容量で週次超過を解消して後日を数えない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let expected = "[Warn] 【7日以内の】終了予定時刻を超過する日が1日あります。最初の超過日: 2026-08-13, 最大超過: 1時間00分。【近々】`尾 週`で候補を確認し、予定を減らすか7日後以降へ延期してください。";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("空白日容量fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let overloaded = add_scheduled_child_for_test(
            &root,
            "2日後120分",
            now + Duration::days(2),
            120,
        );
        overloaded.set_fixed_start(true).unwrap();
        let equal = add_scheduled_child_for_test(
            &root,
            "4日後60分",
            now + Duration::days(4),
            60,
        );
        equal.set_fixed_start(true).unwrap();

        let actual = execute_calendar_command_by_date_for_test(
            command,
            now,
            root,
            HashMap::from([
                (today, 0),
                (today + Duration::days(1), 0),
                (today + Duration::days(2), 60),
                (today + Duration::days(3), 60),
                (today + Duration::days(4), 60),
            ]),
        );

        assert!(actual.contains(expected), "{command}: {actual}");
    }
}

#[test]
fn test_execute_calendarとband_累積超過が縮小しても週次最大値を保持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let expected = "最初の超過日: 2026-08-13, 最大超過: 2時間00分";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("週次最大超過fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        for (days, minutes) in [(0, 30), (1, 30), (2, 180), (3, 30)] {
            let start = now + Duration::days(days);
            let task = add_scheduled_child_for_test(
                &root,
                &format!("{days}日後{minutes}分"),
                start,
                minutes,
            );
            task.set_fixed_start(true).unwrap();
        }

        let actual = execute_calendar_command_for_test(command, now, root, 60);

        assert!(actual.contains(expected), "{command}: {actual}");
        if command == "暦" {
            assert!(actual.contains("2026-08-14(金)\t 1.0時間\t-0時間30分"));
        }
    }
}

#[test]
fn test_execute_calendarとband_容量と作業量が等しければ終了予定警告を表示しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("容量境界fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let task = add_scheduled_child_for_test(&root, "容量と等しい", now, 60);
        task.set_fixed_start(true).unwrap();

        let actual = execute_calendar_command_for_test(command, now, root, 60);

        assert!(
            !actual.contains("【今日の】終了予定時刻"),
            "超過量0は終了予定警告の対象外です: {command}: {actual}"
        );
    }
}

#[test]
fn test_execute_calendarとband_7日後の容量超過を週次警告へ含めない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let seven_days_later = now + Duration::days(7);

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("週次容量境界fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let today = add_scheduled_child_for_test(&root, "今日30分", now, 30);
        today.set_fixed_start(true).unwrap();
        let outside =
            add_scheduled_child_for_test(&root, "7日後120分", seven_days_later, 120);
        outside.set_fixed_start(true).unwrap();

        let actual = execute_calendar_command_for_test(command, now, root, 60);

        assert!(
            !actual.contains("【7日以内の】終了予定時刻"),
            "7日後は今日から6日後までの週次範囲外です: {command}: {actual}"
        );
        assert!(
            !actual.contains("【明日の】終了予定時刻"),
            "空白日を飛ばした2行目を明日と誤認してはいけません: {command}: {actual}"
        );
    }
}

#[test]
fn test_execute_calendarとband_全alertなしで今日の新規task余裕がある場合だけinfoを表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let info = "[Info] 順調です。突発タスクに対応したり1日の終わり際にタスクを新しく積んだりする余裕があります。ひとまずは脇道に逸れずに予定の遂行をしてください。";

    for command in ["暦", "帯"] {
        let roomy_root = new_test_task_handle("余裕ありfixture").unwrap();
        let _ = roomy_root.set_estimated_work_seconds(0);
        let roomy = add_scheduled_child_for_test(&roomy_root, "今日30分", now, 30);
        roomy.set_fixed_start(true).unwrap();
        let roomy_actual = execute_calendar_command_for_test(command, now, roomy_root, 60);
        assert!(roomy_actual.contains(info), "{command}: {roomy_actual}");

        let tight_root = new_test_task_handle("新規task余裕なしfixture").unwrap();
        let _ = tight_root.set_estimated_work_seconds(0);
        let tight = add_scheduled_child_for_test(&tight_root, "今日50分", now, 50);
        tight.set_fixed_start(true).unwrap();
        let tight_actual = execute_calendar_command_for_test(command, now, tight_root, 60);
        assert!(!tight_actual.contains(info), "{command}: {tight_actual}");
    }
}

#[test]
fn test_execute_calendarとband_今日rowなしで容量zeroなら脇道warnを表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 6, 0, 0).unwrap();
    let today = now.date_naive();
    let warning = "[Warn] 脇道に逸れずに予定の遂行をしてください。見積もりを間違えたり突発タスクが発生したりした場合に終了予定時刻に間に合わなくなる可能性があります。";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("今日rowなしfixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let tomorrow = add_scheduled_child_for_test(
            &root,
            "明日30分",
            now + Duration::days(1),
            30,
        );
        tomorrow.set_fixed_start(true).unwrap();

        let actual = execute_calendar_command_by_date_for_test(
            command,
            now,
            root,
            HashMap::from([(today, 0), (today + Duration::days(1), 60)]),
        );

        assert!(actual.contains(warning), "{command}: {actual}");
        assert!(!actual.contains("[Info] 順調です"), "{command}: {actual}");
    }
}

#[test]
fn test_execute_calendar_単発余暇zeroは正符号で表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let root = new_test_task_handle("単発余暇zero fixture").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    root.set_repetition_interval_days_opt(Some(7)).unwrap();
    add_scheduled_child_for_test(&root, "繰り返しタスク", now, 60);

    let actual = execute_calendar_command_for_test("暦", now, root, 60);

    assert!(
        actual.contains("\t 00時間00分\t"),
        "zeroの単発余暇は旧表示どおり正符号である必要があります: {actual}"
    );
}

#[test]
fn test_execute_calendar_余差59点5分以上は0時間60分で表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("余差の分境界fixture").unwrap();
    let _ = task.set_estimated_work_seconds(7_799);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);

    let actual = execute_calendar_command_for_test("暦", now, task, 100);

    assert!(
        actual.contains("\t 0時間60分\t"),
        "59.5分以上60分未満の余差は旧表示どおり0時間60分である必要があります: {actual}"
    );
}

#[test]
fn test_execute_calendar_日付逆順と週区切りと28日境界を固定する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let root = new_test_task_handle("暦複数日fixture").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    add_scheduled_child_for_test(&root, "当日", now, 15);
    add_scheduled_child_for_test(
        &root,
        "月曜日",
        Local.with_ymd_and_hms(2026, 8, 17, 12, 0, 0).unwrap(),
        15,
    );
    add_scheduled_child_for_test(
        &root,
        "28日境界",
        Local.with_ymd_and_hms(2026, 9, 8, 12, 0, 0).unwrap(),
        15,
    );
    add_scheduled_child_for_test(
        &root,
        "29日目",
        Local.with_ymd_and_hms(2026, 9, 9, 12, 0, 0).unwrap(),
        15,
    );

    let actual = execute_calendar_command_for_test("暦", now, root, 10 * 60);
    let lines = actual.lines().collect::<Vec<_>>();
    let boundary_index = lines
        .iter()
        .position(|line| line.starts_with("2026-09-08(火)"))
        .unwrap();
    let monday_index = lines
        .iter()
        .position(|line| line.starts_with("2026-08-17(月)"))
        .unwrap();
    let today_index = lines
        .iter()
        .position(|line| line.starts_with("2026-08-11(火)"))
        .unwrap();

    assert!(boundary_index < monday_index);
    assert!(monday_index < today_index);
    assert_eq!(lines[monday_index + 1], "");
    assert!(!actual.contains("2026-09-09(水)"));
}

#[test]
fn test_format_daily_band_累積境界で端数を丸めて96文字にする() {
    let date = NaiveDate::from_ymd_opt(2026, 8, 15).unwrap();
    let actual = format_band_day_row(
        &BandDayRow {
            date,
            accumulated_rho_diff_seconds: (-Duration::hours(7) - Duration::minutes(8))
                .num_seconds(),
            accumulated_free_diff_seconds: (Duration::hours(46) + Duration::minutes(9))
                .num_seconds(),
            durations: BandDurations {
            unavailable_seconds: 450 * 60,
            elapsed_seconds: 0,
            repetitive_seconds: 855 * 60,
            non_repetitive_seconds: 71 * 60,
            rho_leeway_seconds: 24 * 60,
            },
        },
        true,
    );
    let expected = format!(
        "2026-08-15(土) -07:08 +46:09 [{}{}{}{}{}]",
        "#".repeat(30),
        "=".repeat(57),
        "-".repeat(5),
        ":",
        ".".repeat(3),
    );

    assert_eq!(strip_ansi_escape_sequences(&actual), expected);
}

#[test]
fn test_calculate_daily_band_durations_経過した空き時間を当日だけ計上する() {
    let today = calculate_daily_band_durations(true, 990, 190, 60 * 60, 40 * 60, -1.0);
    let future = calculate_daily_band_durations(false, 990, 990, 60 * 60, 40 * 60, -1.0);

    assert_eq!(today.unavailable_seconds, 450 * 60);
    assert_eq!(today.elapsed_seconds, 800 * 60);
    assert_eq!(today.repetitive_seconds, 40 * 60);
    assert_eq!(today.non_repetitive_seconds, 20 * 60);
    assert_eq!(today.rho_leeway_seconds, 60 * 60);
    assert_eq!(future.elapsed_seconds, 0);
}

#[test]
fn test_format_signed_hours_minutes_符号付きで時分を2桁ゼロ埋めする() {
    assert_eq!(format_signed_seconds(Duration::zero().num_seconds()), "+00:00");
    assert_eq!(
        format_signed_seconds((Duration::hours(6) + Duration::minutes(5)).num_seconds()),
        "+06:05"
    );
    assert_eq!(
        format_signed_seconds((-Duration::hours(6) - Duration::minutes(5)).num_seconds()),
        "-06:05"
    );
}

#[test]
fn test_format_daily_band_当日経過と24時間超過を表示する() {
    let date = NaiveDate::from_ymd_opt(2026, 8, 11).unwrap();
    let actual = format_band_day_row(
        &BandDayRow {
            date,
            accumulated_rho_diff_seconds: (Duration::hours(5) + Duration::minutes(6))
                .num_seconds(),
            accumulated_free_diff_seconds: (-Duration::hours(3) - Duration::minutes(4))
                .num_seconds(),
            durations: BandDurations {
            unavailable_seconds: 450 * 60,
            elapsed_seconds: 800 * 60,
            repetitive_seconds: 476 * 60,
            non_repetitive_seconds: 40 * 60,
            rho_leeway_seconds: 0,
            },
        },
        true,
    );
    let expected = format!(
        "2026-08-11(火) +05:06 -03:04 [{}{}{}]{}",
        "#".repeat(30),
        "x".repeat(53),
        "=".repeat(13),
        ">".repeat(22),
    );

    assert_eq!(strip_ansi_escape_sequences(&actual), expected);
    assert!(actual.ends_with(&format!("\x1b[38;5;196m{}\x1b[39m", ">".repeat(22))));
}

#[test]
fn test_execute_band_日本語と英語で凡例と棒とサマリーを表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("帯出力固定用タスク").unwrap();
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);

    let japanese = execute_calendar_command_for_test("帯", now, task.clone(), 10 * 60);
    let english = execute_calendar_command_for_test("band", now, task, 10 * 60);
    let expected = format!(
        concat!(
            "凡例: # 利用不可  x 経過済み  = 繰返  - 単発  : 余差  . 空き  > 超過  (1文字=15分)\n",
            "\n",
            "2026-08-11(火) -06:00 -09:00 [{}{}{}{}]\n",
            "\n",
            "今のタスクが片付く日付: 4160日後の2037-12-31\n",
            "最大の累積時間: -09時間00分 (2026-08-11), 最大のrhoの差: -1.00 (1900-01-01), 次にタスクを積める日付: 0日後の2026-08-11 (-6時間00分)\n",
            "\n",
            "[Info] 順調です。突発タスクに対応したり1日の終わり際にタスクを新しく積んだりする余裕があります。ひとまずは脇道に逸れずに予定の遂行をしてください。\n",
            "\n",
            "残り拘束時間は0.0時間です\n",
            "完了見込み日時は1.0時間後の2026/08/11 13:00:00です\n",
            "rep ρ = (1.00 + 0.00) / (1.00 + 0.00 + 11 + 30/60) = 0.08, Lq = 0.1\n",
            "one ρ = (1.00 + 0.00) / (1.00 + 0.00 + 11 + 30/60) = 0.08, Lq = 0.1\n",
            "\n",
        ),
        "#".repeat(56),
        "-".repeat(4),
        ":".repeat(24),
        ".".repeat(12),
    );

    assert_eq!(strip_ansi_escape_sequences(&japanese), expected);
    assert_eq!(strip_ansi_escape_sequences(&english), expected);
}

#[test]
fn test_execute_calendarとband_締切日の見積合計超過だけでは締切警告を表示しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let tomorrow = now + Duration::days(1);

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("締切日の見積合計fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let task = add_scheduled_child_for_test(&root, "明日締切の11時間task", now, 11 * 60);
        task.set_deadline_time_opt(Some(tomorrow)).unwrap();
        let task_id = task.get_id().unwrap();
        add_scheduled_child_for_test(&root, "明日の表示行", tomorrow, 1);
        let repository = TestTaskRepository::new(root.clone(), now);
        let scheduled_end = crate::application::schedule_use_case::get_schedule(&repository)
            .unwrap()
            .into_iter()
            .filter(|scheduled| scheduled.actual_task_id() == Some(task_id))
            .map(|scheduled| scheduled.scheduled_end)
            .max()
            .unwrap();
        assert!(scheduled_end <= tomorrow);

        let actual = execute_calendar_command_for_test(command, now, root, 10 * 60);

        assert!(
            !actual.contains("〆切に間に合"),
            "scheduled_endが締切内なら、締切日の見積合計が日次容量を超えても締切警告は不要です: {actual}"
        );
    }
}

#[test]
fn calendar_and_band_report_overnight_deadlines_on_the_previous_logical_date() {
    let now = Local.with_ymd_and_hms(2026, 9, 22, 0, 0, 0).unwrap();
    let start = Local.with_ymd_and_hms(2026, 9, 22, 4, 0, 0).unwrap();
    for duration in [60, 61] {
        let root = new_test_task_handle("集計対象").unwrap();
        root.set_estimated_work_seconds(0).unwrap();
        let task = add_scheduled_child_for_test(&root, "固定タスク", start, duration);
        task.set_fixed_start(true).unwrap();
        let result = execute_command_for_test(root, now, Some(task.get_id().unwrap()), "〆 今日 05:00");
        assert_eq!(
            task.get_deadline_time_opt().unwrap(),
            Some(Local.with_ymd_and_hms(2026, 9, 22, 5, 0, 0).unwrap())
        );
        for command in ["暦", "帯"] {
            let output = execute_calendar_command_with_ansi_color_for_test(
                command, now, result.task.clone(), None, false,
            );
            if duration == 60 {
                assert!(!output.contains("〆切に間に合"), "{command}: {output}");
                if command == "暦" {
                    let row = output.lines().find(|line| line.starts_with("2026-09-21(")).unwrap();
                    assert_eq!(row.split('\t').nth(1).unwrap().trim(), "0.5時間");
                    assert_eq!(row.split('\t').nth(6).unwrap().trim(), "0時間30分");
                }
            } else {
                assert!(output.contains("〆切に間に合わないタスクが1件"), "{command}: {output}");
                assert!(output.contains("対象日: 2026-09-21, 最大超過: 0時間01分"), "{command}: {output}");
            }
        }
    }
}

#[test]
fn test_execute_calendarとband_日次容量に余裕があってもscheduled_endが明日締切を超えれば警告する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let tomorrow_deadline = Local.with_ymd_and_hms(2026, 8, 12, 14, 0, 0).unwrap();
    let expected = "[Warn] 【明日の】〆切に間に合わないタスクが1件あります。対象日: 2026-08-12, 最大超過: 2時間00分。【今日中に】`全 超`で対象を確認し、予定を前倒しするか〆切を調整してください。";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("明日締切超過fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let task = add_scheduled_child_for_test(
            &root,
            "日次容量内の締切超過task",
            Local.with_ymd_and_hms(2026, 8, 12, 15, 0, 0).unwrap(),
            60,
        );
        task.set_fixed_start(true).unwrap();
        task.set_deadline_time_opt(Some(tomorrow_deadline)).unwrap();

        let actual = execute_calendar_command_for_test(command, now, root, 24 * 60);

        assert!(actual.contains(expected), "{command}: {actual}");
    }
}

#[test]
fn test_execute_calendarとband_過去と今日の締切超過をtask単位で今日までcritへ集約する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let expected = "[Crit] 【今日までの】〆切に間に合わないタスクが2件あります。最初の対象日: 2026-08-10, 最大超過: 25時間00分。【ただちに】`全 超`で対象を確認し、予定を前倒しするか〆切を調整してください。";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("今日までの締切超過fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let overdue = add_scheduled_child_for_test(&root, "過去締切task", now, 60);
        overdue.set_fixed_start(true).unwrap();
        overdue
            .set_deadline_time_opt(Some(
                Local.with_ymd_and_hms(2026, 8, 10, 12, 0, 0).unwrap(),
            ))
            .unwrap();
        let today = add_scheduled_child_for_test(
            &root,
            "今日締切task",
            Local.with_ymd_and_hms(2026, 8, 11, 15, 0, 0).unwrap(),
            60,
        );
        today.set_fixed_start(true).unwrap();
        today
            .set_deadline_time_opt(Some(
                Local.with_ymd_and_hms(2026, 8, 11, 14, 0, 0).unwrap(),
            ))
            .unwrap();

        let actual = execute_calendar_command_for_test(command, now, root, 24 * 60);

        assert!(actual.contains(expected), "{command}: {actual}");
    }
}

#[test]
fn test_execute_calendarとband_分割taskの最終終了を一件として締切と秒単位で比較する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let make_root = |deadline| {
        let root = new_test_task_handle("分割task締切fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        let target = add_scheduled_child_for_test(&root, "分割対象task", now, 180);
        target.set_deadline_time_opt(Some(deadline)).unwrap();
        let blocker = add_scheduled_child_for_test(
            &root,
            "分割する固定予定",
            Local.with_ymd_and_hms(2026, 8, 11, 13, 0, 0).unwrap(),
            60,
        );
        blocker.set_fixed_start(true).unwrap();
        (root, target.get_id().unwrap())
    };

    for command in ["暦", "帯"] {
        let exact_deadline = Local.with_ymd_and_hms(2026, 8, 11, 16, 0, 0).unwrap();
        let (exact_root, exact_target_id) = make_root(exact_deadline);
        let repository = TestTaskRepository::new(exact_root.clone(), now);
        let exact_segments = crate::application::schedule_use_case::get_schedule(&repository)
            .unwrap()
            .into_iter()
            .filter(|scheduled| scheduled.actual_task_id() == Some(exact_target_id))
            .collect::<Vec<_>>();
        assert_eq!(exact_segments.len(), 2);
        assert_eq!(exact_segments.last().unwrap().scheduled_end, exact_deadline);

        let exact = execute_calendar_command_for_test(command, now, exact_root, 24 * 60);
        assert!(
            !exact.contains("〆切に間に合"),
            "scheduled_end == deadlineは正常です: {exact}"
        );

        let one_second_early = exact_deadline - Duration::seconds(1);
        let (late_root, late_target_id) = make_root(one_second_early);
        let repository = TestTaskRepository::new(late_root.clone(), now);
        let late_segments = crate::application::schedule_use_case::get_schedule(&repository)
            .unwrap()
            .into_iter()
            .filter(|scheduled| scheduled.actual_task_id() == Some(late_target_id))
            .collect::<Vec<_>>();
        assert_eq!(late_segments.len(), 2);
        assert_eq!(late_segments.last().unwrap().scheduled_end, exact_deadline);

        let late = execute_calendar_command_for_test(command, now, late_root, 24 * 60);
        assert!(late.contains(
            "[Crit] 【今日までの】〆切に間に合わないタスクが1件あります。最初の対象日: 2026-08-11, 最大超過: 0時間01分。"
        ), "{command}: {late}");
    }
}

#[test]
fn test_execute_calendarとband_6日後の締切超過だけを7日以内warnへ含める() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let expected = "[Warn] 【7日以内の】〆切に間に合わないタスクが1件あります。最初の対象日: 2026-08-17, 最大超過: 2時間00分。【近々】`全 超`で対象を確認し、予定を前倒しするか〆切を調整してください。";

    for command in ["暦", "帯"] {
        let root = new_test_task_handle("7日境界fixture").unwrap();
        let _ = root.set_estimated_work_seconds(0);
        for (days, name) in [(6, "6日後の締切超過"), (7, "7日後の締切超過")] {
            let deadline = Local
                .with_ymd_and_hms(2026, 8, 11 + days, 14, 0, 0)
                .unwrap();
            let task = add_scheduled_child_for_test(
                &root,
                name,
                Local
                    .with_ymd_and_hms(2026, 8, 11 + days, 15, 0, 0)
                    .unwrap(),
                60,
            );
            task.set_fixed_start(true).unwrap();
            task.set_deadline_time_opt(Some(deadline)).unwrap();
        }

        let actual = execute_calendar_command_for_test(command, now, root, 24 * 60);

        assert!(actual.contains(expected), "{command}: {actual}");
    }
}

#[test]
fn test_execute_band_凡例と帯を7色の_ansi前景色で表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("帯色出力固定用タスク").unwrap();
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);

    let actual = execute_calendar_command_for_test("帯", now, task, 10 * 60);
    let color = |value: u8, symbol: &str| format!("\x1b[38;5;{value}m{symbol}\x1b[39m");
    let expected = format!(
        concat!(
            "凡例: {} 利用不可  {} 経過済み  {} 繰返  {} 単発  {} 余差  {} 空き  {} 超過  (1文字=15分)\n",
            "\n",
            "2026-08-11(火) {} {} [{}{}{}{}]\n",
            "\n",
            "今のタスクが片付く日付: 4160日後の2037-12-31\n",
            "最大の累積時間: -09時間00分 (2026-08-11), 最大のrhoの差: -1.00 (1900-01-01), 次にタスクを積める日付: 0日後の2026-08-11 (-6時間00分)\n",
            "\n",
            "[Info] 順調です。突発タスクに対応したり1日の終わり際にタスクを新しく積んだりする余裕があります。ひとまずは脇道に逸れずに予定の遂行をしてください。\n",
            "\n",
            "残り拘束時間は0.0時間です\n",
            "完了見込み日時は1.0時間後の2026/08/11 13:00:00です\n",
            "rep ρ = (1.00 + 0.00) / (1.00 + 0.00 + 11 + 30/60) = 0.08, Lq = 0.1\n",
            "one ρ = (1.00 + 0.00) / (1.00 + 0.00 + 11 + 30/60) = 0.08, Lq = 0.1\n",
            "\n",
        ),
        color(110, "#"),
        color(244, "x"),
        color(33, "="),
        color(208, "-"),
        color(28, ":"),
        color(34, "."),
        color(196, ">"),
        color(34, "-06:00"),
        color(34, "-09:00"),
        color(110, &"#".repeat(56)),
        color(208, &"-".repeat(4)),
        color(28, &":".repeat(24)),
        color(34, &".".repeat(12)),
    );

    assert_eq!(actual, expected);
}

#[test]
fn test_execute_band_パイプ出力では_ansi前景色を含めない() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("帯パイプ出力固定用タスク").unwrap();
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);

    let actual = execute_calendar_command_with_ansi_color_for_test(
        "帯",
        now,
        task,
        Some(10 * 60),
        false,
    );

    assert!(!actual.contains("\x1b["));
    assert!(actual.contains("凡例: # 利用不可  x 経過済み"));
}

#[test]
fn test_execute_band_全日空き差分と繰り返し判定を帯へ反映する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let root = new_test_task_handle("帯データフローfixture").unwrap();
    let _ = root.set_estimated_work_seconds(0);
    let repetitive_group = root.create_as_last_child(new_test_task_attr("繰り返しグループ"));
    let _ = repetitive_group.set_estimated_work_seconds(0);
    let _ = repetitive_group.set_repetition_interval_days_opt(Some(7));
    add_scheduled_child_for_test(&repetitive_group, "繰り返しタスク", now, 40);

    let actual = execute_band_command_with_elapsed_for_test("帯", now, root);
    let expected_row = format!(
        "2026-08-11(火) -01:45 -02:30 [{}{}{}{}{}]",
        "#".repeat(30),
        "x".repeat(53),
        "=".repeat(3),
        ":".repeat(7),
        ".".repeat(3),
    );

    assert!(
        strip_ansi_escape_sequences(&actual).contains(&expected_row),
        "{actual}"
    );
}

#[test]
fn test_should_suppress_leaf_tasks_after_command_帯とbandでは葉を追加表示しない() {
    assert!(interactive::should_suppress_leaf_tasks_after_command(
        CommandKind::Band
    ));
    assert!(!interactive::should_suppress_leaf_tasks_after_command(
        CommandKind::Focus
    ));
}

#[test]
fn test_execute_show_all_年なし日付は完全日付と同じ予定を表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let scheduled_start = Local.with_ymd_and_hms(2026, 9, 26, 6, 0, 0).unwrap();
    let task = new_test_task_handle("TARGET_DATE_TASK").unwrap();
    let _ = task.set_start_time(scheduled_start);
    let _ = task.set_pending_until(scheduled_start);
    let _ = task.set_orig_status(Status::Pending);

    let abbreviated = execute_show_all_command_for_test("全 9/26", now, task.clone());
    let full = execute_show_all_command_for_test("全 2026/09/26", now, task.clone());
    let other_date = execute_show_all_command_for_test("全 9/27", now, task);

    assert_eq!(abbreviated, full);
    assert!(abbreviated.contains("TARGET_DATE_TASK"));
    assert!(!other_date.contains("TARGET_DATE_TASK"));
}

#[test]
fn test_execute_show_all_過ぎた年なし日付は翌年の予定を表示する() {
    let now = Local.with_ymd_and_hms(2026, 10, 1, 12, 0, 0).unwrap();
    let scheduled_start = Local.with_ymd_and_hms(2027, 9, 26, 6, 0, 0).unwrap();
    let task = new_test_task_handle("TARGET_DATE_TASK").unwrap();
    let _ = task.set_start_time(scheduled_start);
    let _ = task.set_pending_until(scheduled_start);
    let _ = task.set_orig_status(Status::Pending);

    let abbreviated = execute_show_all_command_for_test("all 9/26", now, task.clone());
    let full = execute_show_all_command_for_test("all 2027/09/26", now, task);

    assert_eq!(abbreviated, full);
    assert!(abbreviated.contains("TARGET_DATE_TASK"));
}

#[test]
fn get_byte_offset_for_deletion_noneを返す場合() {
    let line = "あ";
    let cursor_x = 0;
    let actual = get_byte_offset_for_deletion(line, cursor_x);
    let expected = None;
    assert_eq!(actual, expected);
}

#[test]
fn get_byte_offset_for_deletion_正常系() {
    let line = "あ";
    let cursor_x = 1;
    let actual = get_byte_offset_for_deletion(line, cursor_x);
    let expected = Some(0);
    assert_eq!(actual, expected);
}

#[test]
fn test_report_run_result_load_errorを表示して失敗を返す() {
    let mut stderr = Vec::new();
    let error = TaskRepositoryError::new(
        TaskRepositoryOperation::Load,
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "ParseProject failed for /test/project.yaml: broken YAML",
        ),
    );

    let actual = report_run_result(&mut stderr, Err(RunError::Repository(error)));

    assert!(!actual);
    let output = String::from_utf8(stderr).unwrap();
    assert_eq!(
        output,
        "[Error] repository Load failed: ParseProject failed for /test/project.yaml: broken YAML\n"
    );
}

#[test]
fn test_report_run_result_input切断を表示して失敗を返す() {
    let mut stderr = Vec::new();

    let actual = report_run_result(
        &mut stderr,
        Err(RunError::InputDisconnected {
            save_error_opt: None,
        }),
    );

    assert!(!actual);
    let output = String::from_utf8(stderr).unwrap();
    assert_eq!(output, "[Error] interactive input channel disconnected\n");
}

#[test]
fn test_report_run_result_ctrl_cを表示して失敗を返す() {
    let mut stderr = Vec::new();

    let actual = report_run_result(&mut stderr, Err(RunError::Interrupted));

    assert!(!actual);
    let output = String::from_utf8(stderr).unwrap();
    assert_eq!(output, "[Error] interactive input interrupted\n");
}

#[test]
fn test_parse_non_interactive_command_引数なしは_none() {
    let actual = parse_non_interactive_command(vec![]);
    let expected = None;

    assert_eq!(actual, expected);
}

#[test]
fn test_parse_non_interactive_command_単一引数をコマンドにする() {
    let actual = parse_non_interactive_command(vec!["今".to_string()]);
    let expected = Some(vec!["今".to_string()]);

    assert_eq!(actual, expected);
}

#[test]
fn test_parse_non_interactive_command_複数引数を1コマンドにする() {
    let actual = parse_non_interactive_command(vec!["尾".to_string(), "週".to_string()]);
    let expected = Some(vec!["尾".to_string(), "週".to_string()]);

    assert_eq!(actual, expected);
}

#[test]
fn test_non_interactiveの不正属性値はbusy_time読込前に拒否する() {
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();

    for command in [
        "予 -1",
        "類 invalid",
        "〆 invalid",
        "〆 9/21 9/22",
        "〆 14:30 15:30",
        "〆 消 14:30",
    ] {
        let task = new_test_task_handle("既存").unwrap();
        let original_snapshot = task.snapshot().unwrap();
        let mut repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManagerWithLoadError::default();

        let result = execute_non_interactive_command_at_for_test(
            &mut repository,
            &mut free_time_manager,
            command,
            now,
        );

        assert!(
            matches!(result, Err(RunError::Command(_))),
            "input error must win before busy-time I/O: {command}: {result:?}"
        );
        assert_eq!(free_time_manager.loaded_path(), None, "{command}");
        assert_eq!(repository.load_attempt_count.get(), 0, "{command}");
        assert_eq!(repository.reload_if_changed_attempt_count.get(), 0, "{command}");
        assert_eq!(repository.save_attempt_count.get(), 0, "{command}");
        assert_eq!(
            repository.task.snapshot().unwrap(),
            original_snapshot,
            "{command}"
        );
    }
}

#[test]
fn test_non_interactiveの不正argumentはrepositoryもbusy_timeも読込まず保存しない() {
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();

    for (input, command, field, reason, usage) in [
        (
            "extrude invalid",
            "押",
            "step_days",
            "0以上65535以下の整数で指定してください",
            "押 [days]",
        ),
        (
            "flatten extra",
            "平",
            "arguments",
            "引数の個数が正しくありません",
            "平",
        ),
        (
            "pack extra",
            "詰",
            "arguments",
            "引数の個数が正しくありません",
            "詰",
        ),
        (
            "tree extra",
            "樹",
            "arguments",
            "引数の個数が正しくありません",
            "樹",
        ),
    ] {
        let task = new_test_task_handle("変更しないtask").unwrap();
        let original_snapshot = complete_task_tree_snapshot(&task);
        let mut repository = TestTaskRepository::new(task, now);
        let mut free_time_manager = TestFreeTimeManagerWithLoadError::default();

        let error = execute_non_interactive_command_at_for_test(
            &mut repository,
            &mut free_time_manager,
            input,
            now,
        )
        .expect_err("不正argumentはRunErrorとして返るべきです");

        match &error {
            RunError::Command(CommandError::Parse(parse_error)) => {
                assert_eq!(parse_error.command(), command, "input: {input}");
                assert_eq!(parse_error.field(), field, "input: {input}");
                assert_eq!(parse_error.reason(), reason, "input: {input}");
                assert_eq!(parse_error.usage(), usage, "input: {input}");
            }
            unexpected => panic!("unexpected error for {input}: {unexpected:?}"),
        }
        assert_eq!(
            complete_task_tree_snapshot(&repository.task),
            original_snapshot,
            "{input}"
        );
        assert_eq!(free_time_manager.loaded_path(), None, "{input}");
        assert_eq!(repository.load_attempt_count.get(), 0, "{input}");
        assert_eq!(
            repository.reload_if_changed_attempt_count.get(),
            0,
            "{input}"
        );
        assert_eq!(repository.save_attempt_count.get(), 0, "{input}");
        assert!(repository.operation_trace().is_empty(), "{input}");

        let mut stderr = Vec::new();
        assert!(!report_run_result(&mut stderr, Err(error)), "{input}");
        let output = String::from_utf8(stderr).unwrap();
        let expected = format!(
            "[Error] 入力エラー: {field}: {reason} (コマンド: {command}, 使い方: {usage})\n"
        );
        assert_eq!(output, expected, "input: {input}");
    }
}

#[test]
fn test_non_interactiveのfinish時刻errorはload後に診断し状態を変更せず保存しない() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 27, 12, 0, 0).unwrap();
    let task = new_test_task_handle("終了時刻error対象").unwrap();
    task.set_estimated_work_seconds(45 * 60).unwrap();
    task.set_actual_work_seconds(15 * 60).unwrap();
    let original_snapshot = complete_task_tree_snapshot(&task);
    let mut repository = TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();

    let error = execute_non_interactive_command_at_for_test(
        &mut repository,
        &mut free_time_manager,
        "終 invalid",
        now,
    )
    .expect_err("不正な終了時刻はRunErrorとして返るべきです");

    match &error {
        RunError::Command(CommandError::Parse(parse_error)) => {
            assert_eq!(parse_error.command(), "終");
            assert_eq!(parse_error.field(), "finished_at");
            assert_eq!(parse_error.reason(), "日時が不正です");
            assert_eq!(parse_error.usage(), "終 [今|HH:MM[:SS] [日付]]");
        }
        unexpected => panic!("unexpected error: {unexpected:?}"),
    }
    assert_eq!(
        complete_task_tree_snapshot(&repository.task),
        original_snapshot
    );
    assert_eq!(repository.save_attempt_count.get(), 0);
    assert_eq!(repository.operation_trace(), ["reload_if_changed", "load"]);

    let mut stderr = Vec::new();
    assert!(!report_run_result(&mut stderr, Err(error)));
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "[Error] 入力エラー: finished_at: 日時が不正です (コマンド: 終, 使い方: 終 [今|HH:MM[:SS] [日付]])\n"
    );
}

#[test]
fn test_interactiveのfinish実績overflow診断後のterminal_failureで状態とraw_guardを復元する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local::now();
    let task = new_test_task_handle("完了しないtask").unwrap();
    let task_id = task.get_id().unwrap();
    task.set_estimated_work_seconds(i64::MAX).unwrap();
    task.set_actual_work_seconds(i64::MAX).unwrap();
    let original_snapshot = complete_task_tree_snapshot(&task);
    let revision_observer = seed_clean_task_revision_observer(&storage_dir.path, &task, now);
    let mut repository = TestTaskRepository::new(task, now)
        .with_storage_directory(&storage_dir.path)
        .with_pending_changes(false);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now - Duration::minutes(2);
    let original_focus_started_datetime = focus_started_datetime;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();
    focus_selection_mode.set_explicit(true);
    let original_focus_selection_mode = focus_selection_mode.clone();
    let fail_output = Rc::new(Cell::new(false));
    let output = Rc::new(RefCell::new(Vec::new()));
    let drop_count = Rc::new(Cell::new(0));
    let mut terminal_factory = SharedSignaledFailureTerminalFactory {
        fail_output: Rc::clone(&fail_output),
        output: Rc::clone(&output),
        drop_count: Rc::clone(&drop_count),
        flush_count: Rc::new(Cell::new(0)),
        error_kind: std::io::ErrorKind::PermissionDenied,
        fail_after_output_marker: Some(
            "[Error] 操作エラー: invalid input for additional_actual_work_seconds: actual work seconds overflow\n"
                .to_owned(),
        ),
    };
    let mut input = ScriptedInteractiveInput::command("終");

    let driver_result = run_interactive_runtime_for_test(
        now,
        &mut terminal_factory,
        &mut input,
        &mut repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &mut last_focused_task_id_opt,
        &mut focus_started_datetime,
        &mut focus_selection_mode,
    );
    let result = classify_interactive_run_result(driver_result);

    assert_eq!(drop_count.get(), 1);
    assert!(matches!(
        &result,
        Err(RunError::Command(CommandError::Output(error)))
            if error.kind() == std::io::ErrorKind::PermissionDenied
    ));
    assert_eq!(
        complete_task_tree_snapshot(&repository.task),
        original_snapshot
    );
    assert!(!revision_observer.has_pending_changes().unwrap());
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert_eq!(last_focused_task_id_opt, Some(task_id));
    assert_eq!(focus_started_datetime, original_focus_started_datetime);
    assert_eq!(focus_selection_mode, original_focus_selection_mode);
    assert!(!repository.has_pending_changes.get());
    assert_eq!(repository.save_attempt_count.get(), 0);
    assert_eq!(
        repository.operation_trace(),
        ["reload_if_changed", "load", "has_pending_changes"]
    );
    let terminal_output = String::from_utf8(output.borrow().clone()).unwrap();
    assert_eq!(
        terminal_output
            .lines()
            .filter(|line| line.starts_with("[Error]"))
            .collect::<Vec<_>>(),
        [
            "[Error] 操作エラー: invalid input for additional_actual_work_seconds: actual work seconds overflow"
        ]
    );

    let mut stderr = Vec::new();
    assert!(!report_run_result(&mut stderr, result));
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "[Error] 出力エラー: test interactive output failure\n"
    );
}

#[test]
fn test_interactiveのflatten余分argumentはparse_fatalでもterminal_guardを解放する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local::now();
    let task = new_test_task_handle("変更しないtask").unwrap();
    let task_id = task.get_id().unwrap();
    let original_snapshot = complete_task_tree_snapshot(&task);
    let revision_observer = seed_clean_task_revision_observer(&storage_dir.path, &task, now);
    let mut repository = TestTaskRepository::new(task, now)
        .with_storage_directory(&storage_dir.path)
        .with_pending_changes(false);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();
    focus_selection_mode.set_explicit(true);
    let original_focus_selection_mode = focus_selection_mode.clone();
    let fail_output = Rc::new(Cell::new(false));
    let output = Rc::new(RefCell::new(Vec::new()));
    let drop_count = Rc::new(Cell::new(0));
    let mut terminal_factory = SharedSignaledFailureTerminalFactory {
        fail_output: Rc::clone(&fail_output),
        output,
        drop_count: Rc::clone(&drop_count),
        flush_count: Rc::new(Cell::new(0)),
        error_kind: std::io::ErrorKind::PermissionDenied,
        fail_after_output_marker: Some(
            "[Error] 操作エラー: invalid input for additional_actual_work_seconds: actual work seconds overflow\n"
                .to_owned(),
        ),
    };
    let mut input = ScriptedInteractiveInput::command("flatten extra");

    let driver_result = run_interactive_runtime_for_test(
        now,
        &mut terminal_factory,
        &mut input,
        &mut repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &mut last_focused_task_id_opt,
        &mut focus_started_datetime,
        &mut focus_selection_mode,
    );
    let result = classify_interactive_run_result(driver_result);

    assert_eq!(drop_count.get(), 1);
    assert!(!fail_output.get());
    assert!(matches!(
        &result,
        Err(RunError::Command(CommandError::Parse(error)))
            if error.command() == "平"
                && error.field() == "arguments"
                && error.reason() == "引数の個数が正しくありません"
                && error.usage() == "平"
    ));
    assert_eq!(
        complete_task_tree_snapshot(&repository.task),
        original_snapshot
    );
    assert!(!revision_observer.has_pending_changes().unwrap());
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert_eq!(last_focused_task_id_opt, Some(task_id));
    assert_eq!(focus_started_datetime, now);
    assert_eq!(focus_selection_mode, original_focus_selection_mode);
    assert!(!repository.has_pending_changes.get());
    assert_eq!(repository.save_attempt_count.get(), 0);
    assert_eq!(repository.operation_trace(), ["reload_if_changed", "load"]);

    let mut stderr = Vec::new();
    assert!(!report_run_result(&mut stderr, result));
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "[Error] 入力エラー: arguments: 引数の個数が正しくありません (コマンド: 平, 使い方: 平)\n"
    );
}

#[test]
fn test_execute_non_interactive_command_project作成はoperation時刻を共有する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let previous_synced_time = Local.with_ymd_and_hms(2026, 8, 19, 9, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 8, 20, 14, 30, 45).unwrap();
    let mut task_repository = TestTaskRepository::new(
        new_test_task_handle("既存project").unwrap(),
        previous_synced_time,
    )
    .with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();

    execute_non_interactive_command_at_for_test(
        &mut task_repository,
        &mut free_time_manager,
        "新 snapshot_project 30",
        operation_now,
    )
    .unwrap();

    assert_eq!(task_repository.get_last_synced_time(), operation_now);
    assert_eq!(task_repository.reload_if_changed_attempt_count.get(), 1);
    assert_eq!(task_repository.task.get_name().unwrap(), "snapshot_project");
    assert_eq!(
        task_repository.task.get_create_time().unwrap(),
        operation_now
    );
    assert_eq!(
        task_repository.task.get_start_time().unwrap(),
        operation_now
    );
}

#[test]
fn test_execute_non_interactive_command_finishはoperation時刻を共有する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let previous_synced_time = Local.with_ymd_and_hms(2026, 8, 19, 9, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 8, 20, 14, 30, 45).unwrap();
    let repetitive_parent = new_test_task_handle("反復project").unwrap();
    repetitive_parent
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let focused = repetitive_parent.create_as_last_child(new_test_task_attr("今回の反復task"));
    let focused_id = focused.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(repetitive_parent, previous_synced_time)
        .with_storage_directory(&storage_dir.path);
    task_repository.highest_priority_leaf_task_id_opt = Some(focused_id);
    let mut free_time_manager = TestFreeTimeManager::default();

    execute_non_interactive_command_at_for_test(
        &mut task_repository,
        &mut free_time_manager,
        "終",
        operation_now,
    )
    .unwrap();

    assert_eq!(task_repository.get_last_synced_time(), operation_now);
    assert_eq!(task_repository.reload_if_changed_attempt_count.get(), 1);
    let finished = task_repository
        .get_by_id(focused_id)
        .unwrap()
        .expect("完了対象のtaskはtreeに残るべきです");
    assert_eq!(finished.get_end_time_opt().unwrap(), Some(operation_now));
    let next_repetition = task_repository
        .task
        .get_children()
        .unwrap()
        .into_iter()
        .find(|task| task.get_id().unwrap() != focused_id)
        .expect("反復taskの完了時は次回taskを生成すべきです");
    assert_eq!(next_repetition.get_create_time().unwrap(), operation_now);
}

#[test]
fn test_execute_non_interactive_command_省略作業時間は0秒を加算する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let previous_synced_time = Local.with_ymd_and_hms(2026, 8, 19, 9, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 8, 20, 14, 30, 45).unwrap();
    let focused = new_test_task_handle("作業対象").unwrap();
    focused.set_actual_work_seconds(2 * 60).unwrap();
    let focused_id = focused.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(focused, previous_synced_time)
        .with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();

    execute_non_interactive_command_at_for_test(
        &mut task_repository,
        &mut free_time_manager,
        "働",
        operation_now,
    )
    .unwrap();

    assert_eq!(task_repository.get_last_synced_time(), operation_now);
    assert_eq!(task_repository.reload_if_changed_attempt_count.get(), 1);
    assert_eq!(task_repository.save_attempt_count.get(), 1);
    assert_eq!(
        task_repository
            .get_by_id(focused_id)
            .unwrap()
            .expect("作業対象のtaskはtreeに残るべきです")
            .get_actual_work_seconds()
            .unwrap(),
        2 * 60
    );
}

#[test]
fn test_execute_non_interactive_command_load失敗時はcommandを実行しない() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("変更しないtask").unwrap();
    let task_id = task.get_id().unwrap();
    let original_estimated_work_seconds = task.get_estimated_work_seconds().unwrap();
    let mut task_repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    task_repository.load_should_fail = true;
    let mut free_time_manager = TestFreeTimeManager::default();

    let actual =
        execute_non_interactive_command_for_test(
            &mut task_repository,
            &mut free_time_manager,
            "予 45",
        );

    assert!(matches!(
        actual,
        Err(RunError::Repository(ref error))
            if error.operation() == TaskRepositoryOperation::Load
    ));
    assert_eq!(
        task_repository
            .get_by_id(task_id)
            .unwrap()
            .get_estimated_work_seconds()
            .unwrap(),
        original_estimated_work_seconds
    );
}

#[test]
fn test_execute_non_interactive_command_検証はsaveとfree_time読込を行わない() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("検証対象").unwrap();
    let mut task_repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();

    execute_non_interactive_command_for_test(
        &mut task_repository,
        &mut free_time_manager,
        "検証",
    )
    .unwrap();

    assert_eq!(task_repository.save_attempt_count.get(), 0);
}

#[test]
fn test_verifyのread_only_repository検査はruntimeが所有する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 26, 12, 0, 0).unwrap();
    let task = TaskHandle::with_identity("read-only検証対象", next_test_task_id(), now).unwrap();
    let first_child = task.create_as_last_child(TaskAttr::with_identity(
        "最初の子",
        next_test_task_id(),
        now,
    ));
    first_child.set_priority(7).unwrap();
    first_child
        .set_deadline_time_opt(Some(now + chrono::Duration::days(2)))
        .unwrap();
    first_child.set_estimated_work_seconds(45 * 60).unwrap();
    first_child.set_actual_work_seconds(15 * 60).unwrap();
    first_child
        .set_project_category_opt(Some(ProjectCategory::Investment))
        .unwrap();
    let grandchild = first_child.create_as_last_child(TaskAttr::with_identity(
        "孫",
        next_test_task_id(),
        now,
    ));
    grandchild.set_atomic(true).unwrap();
    grandchild.set_is_on_other_side(true).unwrap();
    let second_child = task.create_as_last_child(TaskAttr::with_identity(
        "二番目の子",
        next_test_task_id(),
        now,
    ));
    second_child.set_orig_status(Status::Done).unwrap();
    second_child.set_end_time_opt(Some(now)).unwrap();
    let original_snapshot = complete_task_tree_snapshot(&task);
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManagerWithLoadError::default();

    execute_non_interactive_command_at_for_test(
        &mut repository,
        &mut free_time_manager,
        "検証",
        now,
    )
    .unwrap();

    assert_eq!(repository.reload_if_changed_attempt_count.get(), 1);
    assert_eq!(repository.load_attempt_count.get(), 1);
    assert_eq!(repository.save_attempt_count.get(), 0);
    assert!(free_time_manager.loaded_path().is_none());
    assert_eq!(
        complete_task_tree_snapshot(&repository.task),
        original_snapshot
    );
}

#[test]
fn test_execute_verify_commandはsemantic_modelを製品writerへ描画する() {
    struct AlwaysFailWriter;

    impl Write for AlwaysFailWriter {
        fn write(&mut self, _buffer: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "verify raw write failure",
            ))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::other("verify flush failure"))
        }
    }

    impl SchronuWriter for AlwaysFailWriter {
        fn writeln_newline(&mut self, _message: &str) -> Result<(), std::io::Error> {
            Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "verify newline failure",
            ))
        }
    }

    fn execute_product_verify(
        stdout: &mut dyn SchronuWriter,
        repository: &mut dyn TaskRepositoryTrait,
        operation_now: DateTime<Local>,
    ) -> Result<(), RunError> {
        execute_verify_command(stdout, repository, operation_now)
    }

    let operation_now = Local.with_ymd_and_hms(2026, 8, 26, 12, 0, 0).unwrap();
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let task = TaskHandle::with_identity(
        "Verify semantic modelの製品経路",
        next_test_task_id(),
        operation_now,
    )
    .unwrap();
    let mut repository =
        TestTaskRepository::new(task, operation_now).with_storage_directory(&storage_dir.path);
    let mut stdout = TestWriter::new_with_newline_prefix("<reset>");

    execute_product_verify(&mut stdout, &mut repository, operation_now).unwrap();

    assert_eq!(stdout.into_string(), "<reset>検証: OK\n");
    assert_eq!(repository.reload_if_changed_attempt_count.get(), 1);
    assert_eq!(repository.load_attempt_count.get(), 1);
    assert_eq!(repository.save_attempt_count.get(), 0);

    let failing_storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&failing_storage_dir.path).unwrap();
    let failing_task = TaskHandle::with_identity(
        "Verify I/O errorの製品経路",
        next_test_task_id(),
        operation_now,
    )
    .unwrap();
    let mut failing_repository = TestTaskRepository::new(failing_task, operation_now)
        .with_storage_directory(&failing_storage_dir.path);
    let mut failing_stdout = AlwaysFailWriter;

    let error = execute_product_verify(
        &mut failing_stdout,
        &mut failing_repository,
        operation_now,
    )
    .unwrap_err();

    match error {
        RunError::Command(CommandError::Output(error)) => {
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
            assert_eq!(error.to_string(), "verify newline failure");
        }
        unexpected => panic!("unexpected Verify output error: {unexpected:?}"),
    }
}

#[test]
fn test_execute_non_interactive_command_gatewayの変換errorをstderrへ表示する() {
    let storage_dir = TestStorageDir::new();
    let project_dir = storage_dir.path.join("broken-project");
    std::fs::create_dir_all(&project_dir).unwrap();
    let project_yaml_path = project_dir.join("project.yaml");
    std::fs::write(
        &project_yaml_path,
        "project:\n  name: broken\n  children: not-an-array\n",
    )
    .unwrap();
    let mut task_repository = TaskRepository::new(storage_dir.path.to_str().unwrap());
    let mut free_time_manager = TestFreeTimeManager::default();

    let result =
        execute_non_interactive_command_for_test(
            &mut task_repository,
            &mut free_time_manager,
            "予 45",
        );
    let mut stderr = Vec::new();
    let succeeded = report_run_result(&mut stderr, result);

    assert!(!succeeded);
    let output = String::from_utf8(stderr).unwrap();
    assert!(output.contains("repository Load failed"));
    assert!(output.contains(project_yaml_path.to_str().unwrap()));
    assert!(output.contains("project.children: must be an array or null"));
}

#[test]
fn test_execute_non_interactive_command_busy_time_slots読込失敗はstderrへ表示しrepository_transactionとcommandを実行しない(
) {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("変更しないtask").unwrap();
    let task_id = task.get_id().unwrap();
    let original_estimated_work_seconds = task.get_estimated_work_seconds().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManagerWithLoadError::default();
    let busy_time_slots_yaml_path = active_config().busy_time_slots_yaml_path.clone();

    let error =
        execute_non_interactive_command_for_test(
            &mut task_repository,
            &mut free_time_manager,
            "予 45",
        )
            .expect_err("busy time slotsの読込失敗はRunErrorとして返るべきです");

    assert!(matches!(
        error,
        RunError::BusyTimeSlots(ref error)
            if error.to_string().contains(busy_time_slots_yaml_path.to_str().unwrap())
                && error.to_string().contains("$")
    ));
    assert_eq!(task_repository.load_attempt_count.get(), 0);
    assert_eq!(task_repository.reload_if_changed_attempt_count.get(), 0);
    assert_eq!(task_repository.save_attempt_count.get(), 0);
    assert_eq!(
        free_time_manager.loaded_path(),
        Some(busy_time_slots_yaml_path.clone())
    );
    assert_eq!(
        task_repository
            .get_by_id(task_id)
            .unwrap()
            .get_estimated_work_seconds()
            .unwrap(),
        original_estimated_work_seconds
    );

    let mut stderr = Vec::new();
    let succeeded = report_run_result(&mut stderr, Err(error));

    assert!(!succeeded);
    let output = String::from_utf8(stderr).unwrap();
    assert!(output.contains("[Error]"));
    assert!(output.contains(busy_time_slots_yaml_path.to_str().unwrap()));
    assert!(output.contains("$"));
}

#[test]
fn test_interactive起動前のbusy_time_slots読込失敗はraw_modeなしでrun_errorとして返す() {
    let mut free_time_manager = TestFreeTimeManagerWithLoadError::default();
    let busy_time_slots_yaml_path = active_config().busy_time_slots_yaml_path.clone();

    let error = load_busy_time_slots_for_interactive_application(
        &mut free_time_manager,
        busy_time_slots_yaml_path.to_str().unwrap(),
    )
    .expect_err("対話起動前の設定読込失敗はRawModeを有効化せずRunErrorとして返すべきです");

    assert!(matches!(
        error,
        RunError::BusyTimeSlots(ref error)
            if error.path() == busy_time_slots_yaml_path.as_path()
                && error.field_path() == "$"
    ));
    assert_eq!(
        free_time_manager.loaded_path(),
        Some(busy_time_slots_yaml_path)
    );
}

#[test]
fn test_cli_repository初期load後はmcpがlockを取得できる() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let mut repository = TaskRepository::new(storage_dir.path.to_str().unwrap());

    let storage_lock = reload_repository_for_cli(&mut repository, now).unwrap();
    drop(storage_lock);

    let mcp_lock = StorageLock::acquire(&storage_dir.path, LockMode::Mcp);
    assert!(mcp_lock.is_ok());
}

#[test]
fn test_cli_repository_transactionは外部更新を再読込してcommandを即時保存する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let mut cli_repository = TaskRepository::new(storage_dir.path.to_str().unwrap());
    drop(reload_repository_for_cli(&mut cli_repository, now).unwrap());

    {
        let _mcp_lock = StorageLock::acquire(&storage_dir.path, LockMode::Mcp).unwrap();
        let mut mcp_repository = TaskRepository::new(storage_dir.path.to_str().unwrap());
        let _ = mcp_repository.sync_clock(now);
        mcp_repository.load().unwrap();
        mcp_repository
            .start_new_project(new_test_task_handle("MCP更新").unwrap())
            .unwrap();
        mcp_repository.save().unwrap();
    }

    run_cli_repository_transaction(&mut cli_repository, now, |repository| {
        repository
            .start_new_project(new_test_task_handle("CLI更新").unwrap())
            .unwrap();
        Ok(())
    })
    .unwrap();

    let _mcp_lock = StorageLock::acquire(&storage_dir.path, LockMode::Mcp).unwrap();
    let mut reloaded = TaskRepository::new(storage_dir.path.to_str().unwrap());
    let _ = reloaded.sync_clock(now);
    reloaded.load().unwrap();
    let names = reloaded
        .get_all_projects()
        .iter()
        .map(|task| task.get_name().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"MCP更新".to_string()));
    assert!(names.contains(&"CLI更新".to_string()));
}

#[test]
fn test_cli_repository_transactionはread_only_operationでsaveしない() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let mut repository = TestTaskRepository::new(new_test_task_handle("cache経路").unwrap(), now)
        .with_storage_directory(&storage_dir.path);
    repository.has_pending_changes.set(false);

    run_cli_repository_transaction(&mut repository, now, |_| Ok(())).unwrap();

    assert_eq!(repository.reload_if_changed_attempt_count.get(), 1);
    assert_eq!(repository.load_attempt_count.get(), 1);
    assert_eq!(repository.save_attempt_count.get(), 0);
}

#[test]
fn test_cli_repository_transactionはload失敗時にcommandもsaveも実行しない() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let mut repository = TestTaskRepository::new(new_test_task_handle("変更前").unwrap(), now)
        .with_storage_directory(&storage_dir.path);
    repository.load_should_fail = true;
    let command_executed = Cell::new(false);

    let result = run_cli_repository_transaction(&mut repository, now, |_| {
        command_executed.set(true);
        Ok(())
    });

    assert!(matches!(result, Err(RunError::Repository(_))));
    assert!(!command_executed.get());
    assert_eq!(repository.save_attempt_count.get(), 0);
    assert!(StorageLock::acquire(&storage_dir.path, LockMode::Mcp).is_ok());
}

#[test]
fn test_cli_repository_transactionはsave失敗をfatalなphase付きerrorにする() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let task = new_test_task_handle("変更前").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    repository.save_failures_remaining.set(1);

    let result = run_cli_repository_transaction(&mut repository, now, |repository| {
        let _ = repository
            .get_by_id(task_id)
            .unwrap()
            .set_estimated_work_seconds(45 * 60);
        Ok(())
    });

    assert!(matches!(
        result,
        Err(RunError::CliRepositoryTransaction(
            CliRepositoryTransactionError::Save(_)
        ))
    ));
    assert_eq!(repository.save_attempt_count.get(), 1);
    assert_eq!(
        repository
            .get_by_id(task_id)
            .unwrap()
            .get_estimated_work_seconds()
            .unwrap(),
        45 * 60
    );
    assert!(StorageLock::acquire(&storage_dir.path, LockMode::Mcp).is_ok());
}

#[test]
fn test_reload後にfocus中taskがdoneなら次候補を選び直す() {
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let root = new_test_task_handle("root").unwrap();
    let done = root.create_as_last_child(new_test_task_attr("完了済みfocus"));
    let _ = done.set_orig_status(Status::Done);
    let next = root.create_as_last_child(new_test_task_attr("次候補"));
    let mut repository = TestTaskRepository::new(root, now);
    repository.highest_priority_leaf_task_id_opt = Some(next.get_id().unwrap());
    let mut focused_task_id_opt = Some(done.get_id().unwrap());
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let changed = reconcile_focus_after_reload(
        &mut repository,
        &mut focused_task_id_opt,
        &mut focus_selection_mode,
    );

    assert!(changed.unwrap());
    assert_eq!(focused_task_id_opt, Some(next.get_id().unwrap()));
}

#[test]
fn test_低優先度modeで外したfocusは低優先度候補を再選択する() {
    let now = Local.with_ymd_and_hms(2026, 8, 16, 12, 0, 0).unwrap();
    let root = new_test_task_handle("root").unwrap();
    let high_priority_task = root.create_as_last_child(new_test_task_attr("高優先度候補"));
    let low_priority_task = root.create_as_last_child(new_test_task_attr("低優先度候補"));
    let high_priority_task_id = high_priority_task.get_id().unwrap();
    let low_priority_task_id = low_priority_task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(root, now);
    repository.highest_priority_leaf_task_id_opt = Some(high_priority_task_id);
    repository.defer_candidate_leaf_task_id_opt = Some(low_priority_task_id);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(high_priority_task_id);
    let focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::lowest_priority(3);

    execute_interactive_command(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &focus_started_datetime,
        &mut focus_selection_mode,
        None,
        now,
        "外",
    )
    .unwrap();

    assert_eq!(focused_task_id_opt, Some(low_priority_task_id));
    assert_eq!(
        focus_selection_mode,
        FocusSelectionMode::lowest_priority(3)
    );
    assert_eq!(
        repository.last_defer_candidate_recent_threshold_opt,
        Some(Local.with_ymd_and_hms(2026, 8, 20, 6, 0, 0).unwrap())
    );
}

#[test]
fn test_tuck_awayは高低mode内でtaskを伏せて見は除外を維持したままfocusする() {
    let now = Local.with_ymd_and_hms(2026, 8, 16, 12, 0, 0).unwrap();
    let task = new_test_task_handle("伏せるtask").unwrap();
    let task_id = task.get_id().unwrap();
    let original_pending_until = task.get_pending_until().unwrap();
    let original_priority = task.get_priority().unwrap();
    let original_start_time = task.get_start_time().unwrap();
    let mut repository = TestTaskRepository::new(task.clone(), now);
    repository.has_pending_changes.set(false);
    repository.highest_priority_leaf_task_id_opt = Some(task_id);
    repository.defer_candidate_leaf_task_id_opt = Some(task_id);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    macro_rules! execute {
        ($command:expr) => {
            execute_interactive_command(
                &mut stdout,
                &mut repository,
                &mut free_time_manager,
                &mut focused_task_id_opt,
                &now,
                &mut focus_selection_mode,
                None,
                now,
                $command,
            )
            .unwrap()
        };
    }

    execute!("tuck");
    assert_eq!(focused_task_id_opt, None);
    assert_eq!(task.get_orig_status().unwrap(), Status::Todo);
    assert_eq!(task.get_pending_until().unwrap(), original_pending_until);
    assert_eq!(task.get_priority().unwrap(), original_priority);
    assert_eq!(task.get_start_time().unwrap(), original_start_time);
    assert!(!repository.has_pending_changes.get());

    execute!("高");
    assert_eq!(focused_task_id_opt, Some(task_id));
    execute!("t");
    assert_eq!(focused_task_id_opt, None);

    execute!(&format!("見 {task_id}"));
    assert_eq!(focused_task_id_opt, Some(task_id));
    execute!("外");
    assert_eq!(focused_task_id_opt, None);

    execute!("低");
    assert_eq!(focused_task_id_opt, Some(task_id));
    execute!("伏");
    assert_eq!(focused_task_id_opt, None);

    execute!("低");
    assert_eq!(focused_task_id_opt, Some(task_id));
    execute!("tuck");
    assert_eq!(focused_task_id_opt, None);

    execute!("高");
    assert_eq!(focused_task_id_opt, Some(task_id));
}

#[test]
fn test_明示focus中の_tuck_awayはtaskを伏せて元modeへ戻る() {
    let now = Local.with_ymd_and_hms(2026, 8, 16, 12, 0, 0).unwrap();
    let task = new_test_task_handle("明示focusから伏せるtask").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(task, now);
    repository.highest_priority_leaf_task_id_opt = Some(task_id);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = None;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    for command in [format!("見 {task_id}"), "tuck".to_string()] {
        execute_interactive_command(
            &mut stdout,
            &mut repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            &now,
            &mut focus_selection_mode,
            None,
            now,
            &command,
        )
        .unwrap();
    }

    let mut expected_mode = FocusSelectionMode::highest_priority();
    expected_mode.tuck_away(task_id);
    assert_eq!(focused_task_id_opt, None);
    assert_eq!(focus_selection_mode, expected_mode);
}

#[test]
fn test_明示focus中の手動navigationは明示状態を維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 16, 12, 0, 0).unwrap();
    let root = new_test_task_handle("root").unwrap();
    let child = root.create_as_last_child(new_test_task_attr("child"));
    let child_id = child.get_id().unwrap();
    let root_id = root.get_id().unwrap();
    let mut repository = TestTaskRepository::new(root, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = None;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    execute_interactive_command(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &mut focus_selection_mode,
        None,
        now,
        &format!("見 {child_id}"),
    )
    .unwrap();
    execute_interactive_command(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &mut focus_selection_mode,
        None,
        now,
        "親",
    )
    .unwrap();

    assert_eq!(focused_task_id_opt, Some(root_id));
    assert!(focus_selection_mode.is_explicit());
}

#[test]
fn test_明示focusした子の完了後は兄弟の状態に従って次focusを決める() {
    let now = Local.with_ymd_and_hms(2026, 8, 16, 12, 0, 0).unwrap();
    for sibling_status in [None, Some(Status::Done), Some(Status::Todo)] {
        let root = new_test_task_handle("project").unwrap();
        let parent = root.create_as_last_child(new_test_task_attr("親"));
        let child = parent.create_as_last_child(new_test_task_attr("完了対象"));
        if let Some(status) = sibling_status {
            parent.create_as_last_child(new_test_task_attr("兄弟"))
                .set_orig_status(status).unwrap();
        }
        let candidate = root.create_as_last_child(new_test_task_attr("自動選択候補"));
        let candidate_id = candidate.get_id().unwrap();
        let child_id = child.get_id().unwrap();
        let mut repository = TestTaskRepository::new(root, now);
        repository.highest_priority_leaf_task_id_opt = Some(candidate_id);
        let mut mode = FocusSelectionMode::highest_priority();
        mode.tuck_away(Uuid::from_u128(9999));
        let expected_mode = mode.clone();
        let mut focus = None;
        let mut output = TestWriter::new();
        let mut free_time = TestFreeTimeManager::default();
        for command in [format!("見 {child_id}"), "終".to_string()] {
            execute_interactive_command(
                &mut output, &mut repository, &mut free_time, &mut focus,
                &now, &mut mode, None, now, &command,
            ).unwrap();
        }

        let expected_focus = if sibling_status == Some(Status::Todo) {
            candidate_id
        } else {
            parent.get_id().unwrap()
        };
        assert_eq!(child.get_orig_status().unwrap(), Status::Done);
        assert_eq!(focus, Some(expected_focus), "sibling_status={sibling_status:?}");
        assert_eq!(mode, expected_mode);
    }
}

#[test]
fn test_明示focus中の終不正入力はerrorを表示してfocusと伏せた一覧を維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 16, 12, 0, 0).unwrap();
    let task = new_test_task_handle("終入力error対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(task.clone(), now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = None;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();
    focus_selection_mode.tuck_away(Uuid::from_u128(9999));

    execute_interactive_command(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &mut focus_selection_mode,
        None,
        now,
        &format!("見 {task_id}"),
    )
    .unwrap();
    let previous_mode = focus_selection_mode.clone();

    execute_interactive_command(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &mut focus_selection_mode,
        None,
        now,
        "終 invalid",
    )
    .unwrap();

    assert_eq!(focused_task_id_opt, Some(task_id));
    assert_eq!(focus_selection_mode, previous_mode);
    assert_eq!(task.get_orig_status().unwrap(), Status::Todo);
    assert_eq!(
        stdout.into_string(),
        "[Error] 入力エラー: finished_at: 日時が不正です (コマンド: 終, 使い方: 終 [今|HH:MM[:SS] [日付]])\n"
    );
}

#[test]
fn test_interactive_task属性更新_不正deadlineはfield付きerrorを表示して状態を維持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 16, 12, 0, 0).unwrap();
    let task = new_test_task_handle("更新対象").unwrap();
    let task_id = task.get_id().unwrap();
    let previous_deadline = Local.with_ymd_and_hms(2026, 8, 20, 23, 59, 59).unwrap();
    let _ = task.set_deadline_time_opt(Some(previous_deadline));
    let mut repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    execute_interactive_command(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &mut focus_selection_mode,
        None,
        now,
        "〆 invalid",
    )
    .unwrap();

    let actual = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(
        actual.get_deadline_time_opt().unwrap(),
        Some(previous_deadline)
    );
    assert!(stdout
        .into_string()
        .contains("[Error] 入力エラー: deadline:"));
}

#[test]
fn test_interactive_submitは製品event経路でload実行保存する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let task = new_test_task_handle("更新対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let outcome = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::Submit { line: " 予 45 " },
    );

    assert!(matches!(
        outcome,
        InteractiveRepositoryEventOutcome::CommandExecuted(CommandKind::Estimate, _)
    ));
    assert_eq!(repository.load_attempt_count.get(), 1);
    assert_eq!(repository.save_attempt_count.get(), 1);
    assert_eq!(
        repository.operation_trace(),
        ["reload_if_changed", "load", "has_pending_changes", "save"]
    );
    assert_eq!(
        repository
            .get_by_id(task_id)
            .unwrap()
            .get_estimated_work_seconds()
            .unwrap(),
        45 * 60
    );
    assert!(StorageLock::acquire(&storage_dir.path, LockMode::Mcp).is_ok());
}

#[test]
fn test_interactive_submit製品経路は再描画対象commandを完了outcomeへ渡す() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 26, 12, 0, 0).unwrap();
    let task = new_test_task_handle("再描画判断対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let outcome = handle_interactive_submit_at(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        "全",
        now,
    );

    assert!(matches!(
        outcome,
        InteractiveRepositoryEventOutcome::CommandExecuted(..)
    ));
    assert_eq!(repository.get_last_synced_time(), now);
    assert!(repository.get_by_id(task_id).unwrap().is_some());
    assert_eq!(repository.load_attempt_count.get(), 1);
    assert_eq!(repository.save_attempt_count.get(), 1);
}

#[test]
fn interactive_backupはsnapshot後のreloadでfocusを再調整する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let snapshot = storage_dir.path.parent().unwrap().join(format!(
        "schronu-controller-backup-{}",
        Uuid::new_v4().hyphenated()
    ));
    let now = Local.with_ymd_and_hms(2026, 9, 6, 12, 0, 0).unwrap();
    let root = new_test_task_handle("backup focus root").unwrap();
    let finished = root.create_as_last_child(new_test_task_attr("finished focus"));
    finished.set_orig_status(Status::Done).unwrap();
    let next = root.create_as_last_child(new_test_task_attr("next focus"));
    let finished_id = finished.get_id().unwrap();
    let next_id = next.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(root, now).with_storage_directory(&storage_dir.path);
    let reload_observed_exclusive_lock = Rc::new(Cell::new(false));
    repository = repository
        .with_reload_lock_contended_signal(Rc::clone(&reload_observed_exclusive_lock));
    repository.highest_priority_leaf_task_id_opt = Some(next_id);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(finished_id);
    let mut last_focused_task_id_opt = Some(finished_id);
    let previous_focus_started_datetime = now - chrono::Duration::hours(1);
    let mut focus_started_datetime = previous_focus_started_datetime;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let outcome = handle_interactive_submit_at(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        &format!("backup {}", snapshot.display()),
        now,
    );

    assert!(matches!(
        outcome,
        InteractiveRepositoryEventOutcome::CommandExecuted(CommandKind::Backup, actual_now)
            if actual_now == now
    ));
    assert_eq!(repository.reload_if_changed_attempt_count.get(), 1);
    assert!(reload_observed_exclusive_lock.get());
    assert_eq!(focused_task_id_opt, Some(next_id));
    assert_eq!(last_focused_task_id_opt, None);
    assert_eq!(focus_started_datetime, now);
    assert!(snapshot.join("manifest.json").is_file());

    std::fs::remove_dir_all(snapshot).unwrap();
}

#[test]
fn interactive_backup_verifyはcurrent_storage非依存で成功とsnapshot_errorを返す() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let snapshot = storage_dir.path.parent().unwrap().join(format!(
        "schronu-controller-verify-{}",
        Uuid::new_v4().hyphenated()
    ));
    crate::adapter::gateway::storage_snapshot::create_snapshot(&storage_dir.path, &snapshot)
        .unwrap();
    std::fs::remove_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 9, 6, 13, 0, 0).unwrap();
    let task = new_test_task_handle("verify focus").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();
    let command = format!("backup verify {}", snapshot.display());

    let outcome = handle_interactive_submit_at(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        &command,
        now,
    );

    assert!(matches!(
        outcome,
        InteractiveRepositoryEventOutcome::CommandExecuted(CommandKind::BackupVerify, actual_now)
            if actual_now == now
    ));
    assert_eq!(repository.reload_if_changed_attempt_count.get(), 0);
    assert!(String::from_utf8_lossy(&stdout.buffer).contains(&format!(
        "backup verify: OK {} revision=",
        snapshot.display()
    )));

    for command in [
        format!("backup\tverify {}", snapshot.display()),
        format!("'backup' verify {}", snapshot.display()),
    ] {
        let outcome = handle_interactive_submit_at(
            &mut stdout,
            &mut repository,
            &mut free_time_manager,
            InteractiveRepositoryState {
                focused_task_id_opt: &mut focused_task_id_opt,
                last_focused_task_id_opt: &mut last_focused_task_id_opt,
                focus_started_datetime: &mut focus_started_datetime,
                focus_selection_mode: &mut focus_selection_mode,
                timer_sessions: None,
            },
            &command,
            now,
        );
        assert!(matches!(
            outcome,
            InteractiveRepositoryEventOutcome::CommandExecuted(CommandKind::BackupVerify, _)
        ));
    }

    let manifest = snapshot.join("manifest.json");
    std::fs::write(&manifest, "{").unwrap();
    let outcome = handle_interactive_submit_at(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        &command,
        now,
    );

    assert!(matches!(
        outcome,
        InteractiveRepositoryEventOutcome::Fatal(RunError::Snapshot(error))
            if error.path() == manifest && error.to_string().contains("Decode failed")
    ));
    std::fs::remove_dir_all(snapshot).unwrap();
}

#[test]
fn interactive_storage_maintenanceの引数errorはcurrent_storageより先に返す() {
    let storage_dir = TestStorageDir::new();
    let now = Local.with_ymd_and_hms(2026, 9, 6, 14, 0, 0).unwrap();
    let task = new_test_task_handle("backup parse focus").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    for (command, usage, expected_kind) in [
        (
            "backup verify",
            "backup verify <snapshot_dir>",
            CommandKind::BackupVerify,
        ),
        (
            "backup verify snapshot extra",
            "backup verify <snapshot_dir>",
            CommandKind::BackupVerify,
        ),
        ("backup", "backup <snapshot_dir>", CommandKind::Backup),
        (
            "backup snapshot extra",
            "backup <snapshot_dir>",
            CommandKind::Backup,
        ),
        (
            r#""back"up snapshot extra"#,
            "backup <snapshot_dir>",
            CommandKind::Backup,
        ),
        (
            r"back\up snapshot extra",
            "backup <snapshot_dir>",
            CommandKind::Backup,
        ),
        (
            "backup\t\"unterminated",
            "double quoteが閉じられていません",
            CommandKind::Backup,
        ),
        (
            r#""back"up verify"#,
            "backup verify <snapshot_dir>",
            CommandKind::BackupVerify,
        ),
        (
            "restore snapshot",
            "restore <snapshot_dir> <destination_dir>",
            CommandKind::Restore,
        ),
        (
            "restore snapshot destination extra",
            "restore <snapshot_dir> <destination_dir>",
            CommandKind::Restore,
        ),
        (
            r"res\tore snapshot",
            "restore <snapshot_dir> <destination_dir>",
            CommandKind::Restore,
        ),
        (
            r#""res"tore current snapshot pre-backup"#,
            "restore current <snapshot_dir> <pre_backup_dir> REPLACE_CURRENT_STORAGE",
            CommandKind::RestoreCurrent,
        ),
        (
            "restore current snapshot \"unterminated",
            "double quoteが閉じられていません",
            CommandKind::RestoreCurrent,
        ),
    ] {
        let outcome = handle_interactive_submit_at(
            &mut stdout,
            &mut repository,
            &mut free_time_manager,
            InteractiveRepositoryState {
                focused_task_id_opt: &mut focused_task_id_opt,
                last_focused_task_id_opt: &mut last_focused_task_id_opt,
                focus_started_datetime: &mut focus_started_datetime,
                focus_selection_mode: &mut focus_selection_mode,
                timer_sessions: None,
            },
            command,
            now,
        );

        assert!(matches!(
            outcome,
            InteractiveRepositoryEventOutcome::CommandExecuted(actual_kind, actual_now)
                if actual_kind == expected_kind && actual_now == now
        ));
        assert!(String::from_utf8_lossy(&stdout.buffer).contains(usage));
    }
    assert_eq!(repository.reload_if_changed_attempt_count.get(), 0);
}

#[test]
fn test_interactive_verifyは出力errorを分類してtransactionを継続する() {
    let operation_now = Local.with_ymd_and_hms(2026, 8, 23, 12, 0, 0).unwrap();

    for error_kind in [
        std::io::ErrorKind::BrokenPipe,
        std::io::ErrorKind::Other,
    ] {
        let storage_dir = TestStorageDir::new();
        std::fs::create_dir_all(&storage_dir.path).unwrap();
        let task = new_test_task_handle("検証対象").unwrap();
        let task_id = task.get_id().unwrap();
        let mut repository = TestTaskRepository::new(
            task,
            operation_now - chrono::Duration::hours(1),
        )
        .with_storage_directory(&storage_dir.path);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut stdout = FlushTrackingWriter::failing_on_nth_flush(2, error_kind);
        let mut focused_task_id_opt = Some(task_id);
        let mut last_focused_task_id_opt = Some(task_id);
        let mut focus_started_datetime = operation_now;
        let mut focus_selection_mode = FocusSelectionMode::highest_priority();

        let outcome = handle_interactive_submit_at(
            &mut stdout,
            &mut repository,
            &mut free_time_manager,
            InteractiveRepositoryState {
                focused_task_id_opt: &mut focused_task_id_opt,
                last_focused_task_id_opt: &mut last_focused_task_id_opt,
                focus_started_datetime: &mut focus_started_datetime,
                focus_selection_mode: &mut focus_selection_mode,
                timer_sessions: None,
            },
            "検証",
            operation_now,
        );

        assert!(matches!(
            outcome,
            InteractiveRepositoryEventOutcome::CommandExecuted(CommandKind::Verify, now)
                if now == operation_now
        ));
        assert_eq!(stdout.flush_count, 2);
        let output = String::from_utf8(stdout.buffer).unwrap();
        assert_eq!(
            output.contains("[Error] 出力エラー: flush failure"),
            error_kind == std::io::ErrorKind::Other
        );
        assert_eq!(repository.get_last_synced_time(), operation_now);
        assert_eq!(repository.save_attempt_count.get(), 1);
        assert_eq!(
            repository.operation_trace(),
            ["reload_if_changed", "load", "has_pending_changes", "save"]
        );
    }
}

#[test]
fn test_interactive_verifyは本文なしで1回だけflushする() {
    let now = Local.with_ymd_and_hms(2026, 8, 26, 12, 0, 0).unwrap();
    let task = new_test_task_handle("interactive検証対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();
    let mut stdout = FlushTrackingWriter::successful(true);

    let execution = execute_interactive_command(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        &now,
        &mut focus_selection_mode,
        None,
        now,
        "検証",
    )
    .unwrap();

    assert_eq!(execution.kind, CommandKind::Verify);
    assert_eq!(String::from_utf8(stdout.buffer).unwrap(), "");
    assert_eq!(stdout.flush_count, 1);
}

#[test]
fn test_interactive_submitとnoninteractive実行は共通command_transaction経路を通る() {
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let mut traces = Vec::new();

    for is_interactive in [false, true] {
        let storage_dir = TestStorageDir::new();
        std::fs::create_dir_all(&storage_dir.path).unwrap();
        let task = new_test_task_handle("更新対象").unwrap();
        let task_id = task.get_id().unwrap();
        let mut repository =
            TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
        let mut free_time_manager = TestFreeTimeManager::default();

        if is_interactive {
            let mut stdout = TestWriter::new();
            let mut focused_task_id_opt = Some(task_id);
            let mut last_focused_task_id_opt = Some(task_id);
            let mut focus_started_datetime = now;
            let mut focus_selection_mode = FocusSelectionMode::highest_priority();

            let outcome = handle_interactive_submit_at(
                &mut stdout,
                &mut repository,
                &mut free_time_manager,
                InteractiveRepositoryState {
                    focused_task_id_opt: &mut focused_task_id_opt,
                    last_focused_task_id_opt: &mut last_focused_task_id_opt,
                    focus_started_datetime: &mut focus_started_datetime,
                    focus_selection_mode: &mut focus_selection_mode,
                    timer_sessions: None,
                },
                " estimate 45 ",
                now,
            );
            assert!(matches!(
                outcome,
                InteractiveRepositoryEventOutcome::CommandExecuted(
                    CommandKind::Estimate,
                    operation_now
                ) if operation_now == now
            ));
        } else {
            execute_non_interactive_command_at_for_test(
                &mut repository,
                &mut free_time_manager,
                "estimate 45",
                now,
            )
            .unwrap();
        }

        assert_eq!(
            repository
                .get_by_id(task_id)
                .unwrap()
                .unwrap()
                .get_estimated_work_seconds()
                .unwrap(),
            45 * 60
        );
        traces.push(repository.operation_trace());
    }

    assert_eq!(traces[0], traces[1]);
    assert_eq!(
        traces[0],
        ["reload_if_changed", "load", "has_pending_changes", "save"]
    );
}

#[test]
fn test_interactive_submitはoperation時刻をcommandと直後renderへ共有する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let previous_synced_time = Local.with_ymd_and_hms(2026, 8, 19, 9, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 8, 20, 14, 30, 45).unwrap();
    let existing = new_test_task_handle("既存project").unwrap();
    let existing_id = existing.get_id().unwrap();
    let mut repository = TestTaskRepository::new(existing, previous_synced_time)
        .with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(existing_id);
    let mut last_focused_task_id_opt = Some(existing_id);
    let mut focus_started_datetime = previous_synced_time;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let outcome = handle_interactive_submit_at(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        " 新 interactive_snapshot 30 ",
        operation_now,
    );
    let render_now = match outcome {
        InteractiveRepositoryEventOutcome::CommandExecuted(CommandKind::NewProject, now) => now,
        _ => panic!("固定時刻のSubmitはcommand実行に成功すべきです"),
    };

    assert_eq!(render_now, operation_now);
    assert_eq!(repository.get_last_synced_time(), operation_now);
    assert_eq!(repository.reload_if_changed_attempt_count.get(), 1);
    assert_eq!(repository.save_attempt_count.get(), 1);
    assert_eq!(repository.task.get_name().unwrap(), "interactive_snapshot");
    assert_eq!(repository.task.get_create_time().unwrap(), operation_now);
    assert_eq!(repository.task.get_start_time().unwrap(), operation_now);
    let output = strip_ansi_escape_sequences(&stdout.into_string());
    assert!(
        output.contains("2026/08/20 14:30:45.000000000> 新 interactive_snapshot 30"),
        "{output}"
    );

    let mut render_stdout = TestWriter::new();
    let _ = render_focused_task(
        &mut render_stdout,
        &repository,
        focused_task_id_opt,
        &mut last_focused_task_id_opt,
        &mut focus_started_datetime,
        render_now,
    );

    assert_eq!(last_focused_task_id_opt, focused_task_id_opt);
    assert_eq!(focus_started_datetime, operation_now);
}

#[test]
fn test_interactive_submitの見は完了済みtaskへの明示focusを更新後も保持する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let root = new_test_task_handle("root").unwrap();
    let done = root.create_as_last_child(new_test_task_attr("完了済みtask"));
    let _ = done.set_orig_status(Status::Done);
    let next = root.create_as_last_child(new_test_task_attr("次候補"));
    let done_id = done.get_id().unwrap();
    let next_id = next.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(root, now).with_storage_directory(&storage_dir.path);
    repository.highest_priority_leaf_task_id_opt = Some(next_id);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(next_id);
    let mut last_focused_task_id_opt = Some(next_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();
    let command = format!("見 {done_id}");

    let submit_outcome = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::Submit { line: &command },
    );

    assert!(matches!(
        submit_outcome,
        InteractiveRepositoryEventOutcome::CommandExecuted(..)
    ));
    assert_eq!(focused_task_id_opt, Some(done_id));

    let refresh_outcome = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::Refresh,
    );

    assert!(matches!(
        refresh_outcome,
        InteractiveRepositoryEventOutcome::Continue
    ));
    assert_eq!(focused_task_id_opt, Some(done_id));
}

#[test]
fn test_interactive_submitは外部完了によるfocus切替時に開始時刻を更新する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let old_focus_started_datetime = Local.with_ymd_and_hms(2020, 8, 12, 12, 0, 0).unwrap();
    let root = new_test_task_handle("root").unwrap();
    let done = root.create_as_last_child(new_test_task_attr("外部で完了したfocus"));
    let _ = done.set_orig_status(Status::Done);
    let next = root.create_as_last_child(new_test_task_attr("次候補"));
    let done_id = done.get_id().unwrap();
    let next_id = next.get_id().unwrap();
    let mut repository = TestTaskRepository::new(root, old_focus_started_datetime)
        .with_storage_directory(&storage_dir.path);
    repository.highest_priority_leaf_task_id_opt = Some(next_id);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(done_id);
    let mut last_focused_task_id_opt = Some(done_id);
    let mut focus_started_datetime = old_focus_started_datetime;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let outcome = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::Submit { line: "" },
    );

    assert!(matches!(
        outcome,
        InteractiveRepositoryEventOutcome::CommandExecuted(..)
    ));
    assert_eq!(focused_task_id_opt, Some(next_id));
    assert!(focus_started_datetime > old_focus_started_datetime);
}

#[test]
fn test_interactive_refreshとctrl_dは外部完了によるfocus切替時に開始時刻を更新する() {
    for event in [
        InteractiveRepositoryEvent::Refresh,
        InteractiveRepositoryEvent::Exit,
    ] {
        let storage_dir = TestStorageDir::new();
        std::fs::create_dir_all(&storage_dir.path).unwrap();
        let old_focus_started_datetime = Local.with_ymd_and_hms(2020, 8, 12, 12, 0, 0).unwrap();
        let root = new_test_task_handle("root").unwrap();
        let done = root.create_as_last_child(new_test_task_attr("外部で完了したfocus"));
        let _ = done.set_orig_status(Status::Done);
        let next = root.create_as_last_child(new_test_task_attr("次候補"));
        let done_id = done.get_id().unwrap();
        let next_id = next.get_id().unwrap();
        let mut repository = TestTaskRepository::new(root, old_focus_started_datetime)
            .with_storage_directory(&storage_dir.path);
        repository.highest_priority_leaf_task_id_opt = Some(next_id);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut stdout = TestWriter::new();
        let mut focused_task_id_opt = Some(done_id);
        let mut last_focused_task_id_opt = Some(done_id);
        let mut focus_started_datetime = old_focus_started_datetime;
        let mut focus_selection_mode = FocusSelectionMode::highest_priority();

        let outcome = handle_interactive_repository_event(
            &mut stdout,
            &mut repository,
            &mut free_time_manager,
            InteractiveRepositoryState {
                focused_task_id_opt: &mut focused_task_id_opt,
                last_focused_task_id_opt: &mut last_focused_task_id_opt,
                focus_started_datetime: &mut focus_started_datetime,
                focus_selection_mode: &mut focus_selection_mode,
                timer_sessions: None,
            },
            event,
        );

        assert!(matches!(
            outcome,
            InteractiveRepositoryEventOutcome::Continue | InteractiveRepositoryEventOutcome::Exit
        ));
        assert_eq!(focused_task_id_opt, Some(next_id));
        assert_eq!(last_focused_task_id_opt, None);
        assert!(focus_started_datetime > old_focus_started_datetime);
    }
}

#[test]
fn test_interactive_commandによるfocus切替は次のrender時刻を開始時刻にする() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let old_focus_started_datetime = Local.with_ymd_and_hms(2020, 8, 12, 12, 0, 0).unwrap();
    let first_render_datetime = Local.with_ymd_and_hms(2026, 8, 12, 13, 0, 0).unwrap();
    let second_render_datetime = Local.with_ymd_and_hms(2026, 8, 12, 14, 0, 0).unwrap();
    let task = new_test_task_handle("focus対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(task, old_focus_started_datetime)
        .with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = old_focus_started_datetime;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let outcome = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::Submit { line: "高" },
    );
    let _ = render_focused_task(
        &mut stdout,
        &repository,
        focused_task_id_opt,
        &mut last_focused_task_id_opt,
        &mut focus_started_datetime,
        first_render_datetime,
    );
    let _ = render_focused_task(
        &mut stdout,
        &repository,
        focused_task_id_opt,
        &mut last_focused_task_id_opt,
        &mut focus_started_datetime,
        second_render_datetime,
    );

    assert!(matches!(
        outcome,
        InteractiveRepositoryEventOutcome::CommandExecuted(..)
    ));
    assert_eq!(focused_task_id_opt, Some(task_id));
    assert_eq!(last_focused_task_id_opt, Some(task_id));
    assert_eq!(focus_started_datetime, first_render_datetime);
}

#[test]
fn test_interactive_submitはload失敗ならretryしsave失敗ならfatalにする() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();

    for (load_should_fail, save_failures, expected_fatal) in [(true, 0, false), (false, 1, true)] {
        let task = new_test_task_handle("更新対象").unwrap();
        let task_id = task.get_id().unwrap();
        let mut repository =
            TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
        repository.load_should_fail = load_should_fail;
        repository.save_failures_remaining.set(save_failures);
        let mut free_time_manager = TestFreeTimeManager::default();
        let mut stdout = TestWriter::new();
        let mut focused_task_id_opt = Some(task_id);
        let mut last_focused_task_id_opt = Some(task_id);
        let mut focus_started_datetime = now;
        let mut focus_selection_mode = FocusSelectionMode::highest_priority();

        let outcome = handle_interactive_repository_event(
            &mut stdout,
            &mut repository,
            &mut free_time_manager,
            InteractiveRepositoryState {
                focused_task_id_opt: &mut focused_task_id_opt,
                last_focused_task_id_opt: &mut last_focused_task_id_opt,
                focus_started_datetime: &mut focus_started_datetime,
                focus_selection_mode: &mut focus_selection_mode,
                timer_sessions: None,
            },
            InteractiveRepositoryEvent::Submit { line: "予 45" },
        );

        assert_eq!(
            matches!(outcome, InteractiveRepositoryEventOutcome::Fatal(_)),
            expected_fatal
        );
        assert_eq!(
            matches!(outcome, InteractiveRepositoryEventOutcome::Retry(_)),
            !expected_fatal
        );
        assert_eq!(
            repository.save_attempt_count.get(),
            usize::from(!load_should_fail)
        );
        assert_eq!(
            repository.operation_trace(),
            if load_should_fail {
                vec!["reload_if_changed", "load"]
            } else {
                vec!["reload_if_changed", "load", "has_pending_changes", "save"]
            }
        );
    }
}

#[test]
fn test_interactive_refreshは再読込後にlockを解放する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let task = new_test_task_handle("表示対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let outcome = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::Refresh,
    );

    assert!(matches!(
        outcome,
        InteractiveRepositoryEventOutcome::Continue
    ));
    assert_eq!(repository.load_attempt_count.get(), 1);
    assert_eq!(repository.reload_if_changed_attempt_count.get(), 1);
    assert_eq!(repository.save_attempt_count.get(), 0);
    assert_eq!(
        repository.operation_trace(),
        ["reload_if_changed", "load"]
    );
    assert!(StorageLock::acquire(&storage_dir.path, LockMode::Mcp).is_ok());
}

#[test]
fn test_interactive_ctrl_cは成功済みcommandを再保存せずfatal終了する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let task = new_test_task_handle("更新対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let submitted = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::Submit { line: "予 45" },
    );
    let interrupted = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::Interrupted,
    );

    assert!(matches!(
        submitted,
        InteractiveRepositoryEventOutcome::CommandExecuted(..)
    ));
    assert!(matches!(
        interrupted,
        InteractiveRepositoryEventOutcome::Fatal(RunError::Interrupted)
    ));
    assert_eq!(repository.save_attempt_count.get(), 1);
}

#[test]
fn test_interactive_input切断はreload後に保存してfatal終了する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let task = new_test_task_handle("保存対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let outcome = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::InputDisconnected,
    );

    assert!(matches!(
        outcome,
        InteractiveRepositoryEventOutcome::Fatal(_)
    ));
    assert_eq!(repository.load_attempt_count.get(), 1);
    assert_eq!(repository.save_attempt_count.get(), 1);
    assert!(StorageLock::acquire(&storage_dir.path, LockMode::Mcp).is_ok());
}

#[test]
fn test_interactive_ctrl_dは製品event経路でreload後に保存して終了する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let task = new_test_task_handle("保存対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let outcome = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::Exit,
    );

    assert!(matches!(outcome, InteractiveRepositoryEventOutcome::Exit));
    assert_eq!(repository.load_attempt_count.get(), 1);
    assert_eq!(repository.save_attempt_count.get(), 1);
    assert!(StorageLock::acquire(&storage_dir.path, LockMode::Mcp).is_ok());
}

#[test]
fn test_interactive_input読込errorは製品event経路でreload後に保存してfatal終了する() {
    let storage_dir = TestStorageDir::new();
    std::fs::create_dir_all(&storage_dir.path).unwrap();
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let task = new_test_task_handle("保存対象").unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository =
        TestTaskRepository::new(task, now).with_storage_directory(&storage_dir.path);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = Some(task_id);
    let mut focus_started_datetime = now;
    let mut focus_selection_mode = FocusSelectionMode::highest_priority();

    let outcome = handle_interactive_repository_event(
        &mut stdout,
        &mut repository,
        &mut free_time_manager,
        InteractiveRepositoryState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
            focus_selection_mode: &mut focus_selection_mode,
            timer_sessions: None,
        },
        InteractiveRepositoryEvent::InputRead(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "stdin read failure",
        )),
    );

    assert!(matches!(
        outcome,
        InteractiveRepositoryEventOutcome::Fatal(RunError::InputRead {
            input_error,
            save_error_opt: None,
        }) if input_error.kind() == std::io::ErrorKind::BrokenPipe
    ));
    assert_eq!(repository.load_attempt_count.get(), 1);
    assert_eq!(repository.save_attempt_count.get(), 1);
    assert!(StorageLock::acquire(&storage_dir.path, LockMode::Mcp).is_ok());
}

#[test]
fn test_format_focus_progress_100パーセントで全区画を塗る() {
    let actual = format_focus_progress(60 * 60, 59 * 60, 60);

    assert_eq!(actual, format!("[{}] 100%", "█".repeat(100)));
}

#[test]
fn test_format_focus_progress_101パーセントで超過記号を表示する() {
    let actual = format_focus_progress(100, 101, 0);

    assert_eq!(actual, format!("[{}]> 101%", "█".repeat(100)));
}

#[test]
fn test_format_focus_progress_114パーセントで超過分の記号を表示する() {
    let actual = format_focus_progress(100, 114, 0);

    assert_eq!(
        actual,
        format!("[{}]{} 114%", "█".repeat(100), ">".repeat(14))
    );
}

#[test]
fn test_format_focus_progress_超過記号数は従来どおり上限を設けない() {
    assert_eq!(
        format_focus_progress(100, 201, 0),
        format!("[{}]{} 201%", "█".repeat(100), ">".repeat(101))
    );
    assert_eq!(
        format_focus_progress(100, 300, 0),
        format!("[{}]{} 300%", "█".repeat(100), ">".repeat(200))
    );
}

#[test]
fn test_format_focus_progress_開始直後は実経過0秒として扱う() {
    let actual = format_focus_progress(100 * 60, 0, 0);

    assert_eq!(actual, format!("[{}] 0%", "░".repeat(100)));
}

#[test]
fn test_format_focus_progress_見積未算定なら負の入力でも従来表示を維持する() {
    let expected = format!("[{}] --%", "-".repeat(100));

    assert_eq!(format_focus_progress(0, -1, -1), expected);
    assert_eq!(format_focus_progress(-1, -1, -1), expected);
}

#[test]
fn test_format_focus_progress_負のlegacy入力は合計を0以上へ丸める() {
    let one_percent = format!("[█{}] 1%", "░".repeat(99));
    let zero_percent = format!("[{}] 0%", "░".repeat(100));

    assert_eq!(format_focus_progress(100, -1, 2), one_percent);
    assert_eq!(format_focus_progress(100, 2, -1), one_percent);
    assert_eq!(format_focus_progress(100, -2, -1), zero_percent);
}

#[test]
fn test_format_focus_progress_見積と作業時間を秒数基準で計算する() {
    let actual = format_focus_progress(4 * 60 + 33, 0, 2 * 60);

    assert_eq!(
        actual,
        format!("[{}{}] 43%", "█".repeat(43), "░".repeat(57))
    );
}

#[test]
fn test_format_focus_progress_表示が2分でも実経過秒数を使う() {
    let actual = format_focus_progress(4 * 60 + 33, 0, 60);

    assert_eq!(
        actual,
        format!("[{}{}] 21%", "█".repeat(21), "░".repeat(79))
    );
}

#[test]
fn test_format_focus_progress_99パーセントでは1区画を未達として残す() {
    let actual = format_focus_progress(100, 99, 0);

    assert_eq!(actual, format!("[{}░] 99%", "█".repeat(99)));
}

#[test]
fn test_make_messages_about_focus_既存実績と表示中の作業時間から進捗を表示する() {
    let focus_started_datetime = Local.with_ymd_and_hms(2026, 7, 25, 12, 0, 0).unwrap();
    let now = Local.with_ymd_and_hms(2026, 7, 25, 12, 19, 0).unwrap();
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_actual_work_seconds(10 * 60);

    let actual = rendered_focus_messages_for_test(&task, &focus_started_datetime, &now);

    assert!(actual[0].ends_with("focusing for 20 minutes"));
    assert_eq!(
        actual[1],
        format!("[{}{}] 48%", "█".repeat(48), "░".repeat(52))
    );
}

#[test]
fn test_make_messages_about_focus_バーを1パーセント単位で表示する() {
    let focus_started_datetime = Local.with_ymd_and_hms(2026, 7, 25, 12, 0, 0).unwrap();
    let now = Local.with_ymd_and_hms(2026, 7, 25, 12, 19, 0).unwrap();
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_estimated_work_seconds(100 * 60);
    let _ = task.set_actual_work_seconds(39 * 60);

    let actual = rendered_focus_messages_for_test(&task, &focus_started_datetime, &now);

    assert!(actual[0].ends_with("focusing for 20 minutes"));
    assert_eq!(
        actual[1],
        format!("[{}{}] 58%", "█".repeat(58), "░".repeat(42))
    );
}

#[test]
fn test_make_messages_about_focus_見積時間超過時はバーだけ100パーセントを上限にする() {
    let focus_started_datetime = Local.with_ymd_and_hms(2026, 7, 25, 12, 0, 0).unwrap();
    let now = Local.with_ymd_and_hms(2026, 7, 25, 12, 59, 0).unwrap();
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_estimated_work_seconds(100 * 60);
    let _ = task.set_actual_work_seconds(57 * 60);

    let actual = rendered_focus_messages_for_test(&task, &focus_started_datetime, &now);

    assert!(actual[0].ends_with("focusing for 60 minutes"));
    assert_eq!(
        actual[1],
        format!("[{}]{} 116%", "█".repeat(100), ">".repeat(16))
    );
}

#[test]
fn test_make_messages_about_focus_見積時間が0なら進捗を未算定として表示する() {
    let focus_started_datetime = Local.with_ymd_and_hms(2026, 7, 25, 12, 0, 0).unwrap();
    let now = Local.with_ymd_and_hms(2026, 7, 25, 12, 19, 0).unwrap();
    let task = new_test_task_handle("タスク").unwrap();
    let _ = task.set_estimated_work_seconds(0);
    let _ = task.set_actual_work_seconds(10 * 60);

    let actual = rendered_focus_messages_for_test(&task, &focus_started_datetime, &now);

    assert!(actual[0].ends_with("focusing for 20 minutes"));
    assert_eq!(actual[1], format!("[{}] --%", "-".repeat(100)));
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum FocusStageFailure {
    Ancestors,
    Category,
    Attr,
    Timing,
}

struct CharacterizationFocusDisplaySource {
    failure: FocusStageFailure,
    has_focused_task: bool,
    focus_started_at: DateTime<Local>,
    now: DateTime<Local>,
}

impl FocusDisplaySource for CharacterizationFocusDisplaySource {
    fn build_ancestors(&self) -> Result<DisplayModel, ApplicationError> {
        if self.failure == FocusStageFailure::Ancestors {
            Err(ApplicationError::TaskTree(TaskTreeError::Borrow))
        } else {
            Ok(DisplayModel::Tree(super::renderer::TreeDisplay::Ancestors {
                rows: vec![],
            }))
        }
    }

    fn build_header(&self) -> Option<Result<FocusDisplay, ApplicationError>> {
        self.has_focused_task.then(|| {
            if self.failure == FocusStageFailure::Category {
                Err(ApplicationError::TaskTree(TaskTreeError::Borrow))
            } else {
                Ok(FocusDisplay::Header {
                    project_category: Some(ProjectCategory::Investment),
                    project_priority: 13,
                    task_attr: if self.failure == FocusStageFailure::Attr {
                        Err(TaskTreeError::Borrow)
                    } else {
                        Ok(Box::new(TaskAttr::with_identity(
                            "部分表示対象",
                            Uuid::from_u128(42),
                            self.focus_started_at,
                        )))
                    },
                })
            }
        })
    }

    fn build_timing(&self) -> Option<Result<FocusDisplay, ApplicationError>> {
        self.has_focused_task.then(|| {
            if self.failure == FocusStageFailure::Timing {
                Err(ApplicationError::TaskTree(TaskTreeError::Borrow))
            } else {
                Ok(FocusDisplay::Timing {
                    estimated_work_seconds: 60 * 60,
                    actual_work_seconds: 10 * 60,
                    focus_started_at: self.focus_started_at,
                    now: self.now,
                })
            }
        })
    }
}

fn focus_stage_source(failure: FocusStageFailure) -> CharacterizationFocusDisplaySource {
    CharacterizationFocusDisplaySource {
        failure,
        has_focused_task: true,
        focus_started_at: Local.with_ymd_and_hms(2026, 8, 23, 12, 0, 0).unwrap(),
        now: Local.with_ymd_and_hms(2026, 8, 23, 12, 20, 0).unwrap(),
    }
}

fn assert_fragments_in_order(output: &str, fragments: &[&str]) {
    let mut remaining = output;
    for fragment in fragments {
        let index = remaining
            .find(fragment)
            .unwrap_or_else(|| panic!("missing fragment {fragment:?} in {output:?}"));
        remaining = &remaining[index + fragment.len()..];
    }
}

#[test]
fn test_render_focus_from_source_ancestor_error後もfocus詳細を描画してflushする() {
    let mut writer = FlushTrackingWriter::successful(false);

    let _ = render_focus_from_source(
        &mut writer,
        &focus_stage_source(FocusStageFailure::Ancestors),
    );

    let output = String::from_utf8(writer.buffer.clone()).unwrap();
    assert_fragments_in_order(
        &output,
        &[
            "[Error] 操作エラー: task tree operation failed: cannot borrow task tree data",
            "focused task is: project_category=資 project_priority=13",
            "Ok( {",
            "minutes left",
            "] 50%",
        ],
    );
    assert_eq!(writer.flush_count, 1);
    assert_eq!(writer.flush_buffer_lengths, [writer.buffer.len()]);
}

#[test]
fn test_render_focus_from_source_categoryとgetterのerror時もそれ以前の出力を保持する() {
    let mut category_error_writer = FlushTrackingWriter::successful(false);
    let _ = render_focus_from_source(
        &mut category_error_writer,
        &focus_stage_source(FocusStageFailure::Category),
    );
    let category_error_output = String::from_utf8(category_error_writer.buffer.clone()).unwrap();
    assert!(category_error_output.starts_with("\n\n[Error] 操作エラー:"));
    assert!(!category_error_output.contains("focused task is:"));
    assert_eq!(category_error_writer.flush_count, 0);

    let mut attr_error_writer = FlushTrackingWriter::successful(false);
    let _ = render_focus_from_source(
        &mut attr_error_writer,
        &focus_stage_source(FocusStageFailure::Attr),
    );
    let attr_error_output = String::from_utf8(attr_error_writer.buffer.clone()).unwrap();
    assert_fragments_in_order(
        &attr_error_output,
        &[
            "\n\nfocused task is: project_category=資 project_priority=13",
            "Err(Borrow)",
            "minutes left",
            "] 50%",
        ],
    );
    assert_eq!(attr_error_writer.flush_count, 1);
    assert_eq!(
        attr_error_writer.flush_buffer_lengths,
        [attr_error_writer.buffer.len()]
    );

    let mut timing_error_writer = FlushTrackingWriter::successful(false);
    let _ = render_focus_from_source(
        &mut timing_error_writer,
        &focus_stage_source(FocusStageFailure::Timing),
    );
    let timing_error_output = String::from_utf8(timing_error_writer.buffer.clone()).unwrap();
    assert_fragments_in_order(
        &timing_error_output,
        &[
            "\n\nfocused task is: project_category=資 project_priority=13",
            "Ok( {",
            "[Error] 操作エラー: task tree operation failed: cannot borrow task tree data",
        ],
    );
    assert!(!timing_error_output.contains("minutes left"));
    assert_eq!(timing_error_writer.flush_count, 0);
}

#[test]
fn test_render_focused_task_repositoryにfocus対象が無くても空ancestorだけ描画する() {
    let now = Local.with_ymd_and_hms(2026, 8, 23, 12, 20, 0).unwrap();
    let repository = TestTaskRepository::new(new_test_task_handle("別task").unwrap(), now);
    let mut writer = FlushTrackingWriter::successful(false);
    let missing_id = Uuid::from_u128(999);
    let mut last_focused_task_id_opt = None;
    let mut focus_started_datetime = now - Duration::minutes(10);

    let _ = render_focused_task(
        &mut writer,
        &repository,
        Some(missing_id),
        &mut last_focused_task_id_opt,
        &mut focus_started_datetime,
        now,
    );

    assert_eq!(writer.buffer, b"\n\n");
    assert_eq!(writer.flush_count, 0);
}

#[test]
fn test_render_focused_task_focus描画後に1回flushする() {
    let now = Local.with_ymd_and_hms(2026, 8, 23, 12, 20, 0).unwrap();
    let focus_started_datetime = Local.with_ymd_and_hms(2026, 8, 23, 12, 0, 0).unwrap();
    let task = new_test_task_handle("flush契約のFocus").unwrap();
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_actual_work_seconds(10 * 60);
    let expected_attr_debug = format!("{:?}", task.get_attr());
    let task_id = task.get_id().unwrap();
    let repository = TestTaskRepository::new(task, now);
    let mut writer = FlushTrackingWriter::successful(false);
    let mut last_focused_task_id_opt = None;
    let mut actual_focus_started_datetime = focus_started_datetime;

    let _ = render_focused_task(
        &mut writer,
        &repository,
        Some(task_id),
        &mut last_focused_task_id_opt,
        &mut actual_focus_started_datetime,
        now,
    );

    let output = String::from_utf8(writer.buffer.clone()).unwrap();
    assert!(output.contains("focused task is:"));
    assert!(output.lines().any(|line| line == expected_attr_debug));
    assert_eq!(writer.flush_count, 1);
    assert_eq!(writer.flush_buffer_lengths, [writer.buffer.len()]);
}

#[test]
fn test_render_interactive_screen_起動時と自動更新時の既定表示は帯() {
    let now = Local.with_ymd_and_hms(2026, 8, 12, 12, 0, 0).unwrap();
    let task = new_test_task_handle("対話画面表示対象").unwrap();
    let task_id = task.get_id().unwrap();
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManagerForBand;
    let mut stdout = TestWriter::new();
    let mut focused_task_id_opt = Some(task_id);
    let mut last_focused_task_id_opt = None;
    let mut focus_started_datetime = now;

    let _ = render_interactive_screen(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        FocusRenderState {
            focused_task_id_opt: &mut focused_task_id_opt,
            last_focused_task_id_opt: &mut last_focused_task_id_opt,
            focus_started_datetime: &mut focus_started_datetime,
        },
        now,
    );

    let output = stdout.into_string();
    let band_line = output
        .lines()
        .find(|line| line.starts_with("2026-08-12(水) "))
        .expect("起動時と自動更新時には日次帯を表示する");
    let plain_band_line = strip_ansi_escape_sequences(band_line);
    let band = plain_band_line
        .split_once('[')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(band, _)| band)
        .expect("日次帯は角括弧内に表示する");
    assert_eq!(band.chars().count(), BAND_SEGMENTS);
    assert!(!output.contains("日          \t空          \t空差"));
}

#[test]
fn test_idle_refresh_deadline_現在時刻の60秒後を返す() {
    let now = Instant::now();

    assert_eq!(
        idle_refresh_deadline(now).duration_since(now),
        StdDuration::from_secs(60)
    );
}

#[test]
fn test_idle_wait_duration_期限までの残り時間を返す() {
    let now = Instant::now();
    let deadline = now + StdDuration::from_secs(15);

    assert_eq!(
        idle_wait_duration(deadline, now + StdDuration::from_secs(5)),
        StdDuration::from_secs(10)
    );
}

#[test]
fn test_idle_wait_duration_期限を過ぎていれば0秒を返す() {
    let now = Instant::now();
    let deadline = now + StdDuration::from_secs(15);

    assert_eq!(
        idle_wait_duration(deadline, now + StdDuration::from_secs(16)),
        StdDuration::ZERO
    );
}

#[test]
fn test_try_save_before_exit_保存成功なら終了可能にする() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task_repository = TestTaskRepository::new(new_test_task_handle("保存対象").unwrap(), now);
    let mut stdout = TestWriter::new();

    let actual = try_save_before_exit(&mut stdout, &task_repository).unwrap();

    assert!(actual);
    assert_eq!(stdout.into_string(), "");
}

#[test]
fn test_try_save_before_exit_保存失敗ならerrorを表示して終了を止める() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("memoryに残すtask").unwrap();
    let task_id = task.get_id().unwrap();
    let task_repository = TestTaskRepository::new(task, now);
    task_repository.save_failures_remaining.set(1);
    let mut stdout = FlushTrackingWriter::successful(true);

    let actual = try_save_before_exit(&mut stdout, &task_repository).unwrap();

    assert!(!actual);
    assert_eq!(
        task_repository
            .get_by_id(task_id)
            .unwrap()
            .get_name()
            .unwrap(),
        "memoryに残すtask"
    );
    assert_eq!(stdout.flush_count, 1);
    let output = String::from_utf8(stdout.buffer).unwrap();
    assert!(output.contains("[Error]"));
    assert!(output.contains("WriteFile"));
    assert!(output.contains("/test/project.yaml"));
    assert!(output.contains("test save failure"));
}

#[test]
fn test_handle_input_disconnected_保存を1回試して入力異常を返す() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for save_failures in [0, 1] {
        let task_repository =
            TestTaskRepository::new(new_test_task_handle("保存対象").unwrap(), now);
        task_repository.save_failures_remaining.set(save_failures);

        let actual = handle_input_disconnected(&task_repository);

        assert!(matches!(
            &actual,
            RunError::InputDisconnected {
                save_error_opt
            } if save_error_opt.is_some() == (save_failures == 1)
        ));
        assert_eq!(task_repository.save_attempt_count.get(), 1);
        let message = actual.to_string();
        assert!(message.contains("interactive input channel disconnected"));
        if save_failures == 1 {
            assert!(message.contains("repository Save failed"));
            assert!(message.contains("test save failure"));
        }
    }
}

#[test]
fn test_handle_input_read_error_保存を1回試して両方のerrorを保持する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();

    for save_failures in [0, 1] {
        let task_repository =
            TestTaskRepository::new(new_test_task_handle("保存対象").unwrap(), now);
        task_repository.save_failures_remaining.set(save_failures);

        let actual = handle_input_read_error(
            &task_repository,
            std::io::Error::new(std::io::ErrorKind::BrokenPipe, "stdin read failure"),
        );

        assert!(matches!(
            &actual,
            RunError::InputRead {
                input_error,
                save_error_opt,
            } if input_error.kind() == std::io::ErrorKind::BrokenPipe
                && save_error_opt.is_some() == (save_failures == 1)
        ));
        assert_eq!(task_repository.save_attempt_count.get(), 1);
        let message = actual.to_string();
        assert!(message.contains("stdin read failure"));
        if save_failures == 1 {
            assert!(message.contains("repository Save failed"));
            assert!(message.contains("test save failure"));
        }
    }
}

#[test]
fn test_try_exit_interactive_保存失敗後の再試行で成功する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("再試行中もmemoryに残すtask").unwrap();
    let task_id = task.get_id().unwrap();
    let mut task_repository = TestTaskRepository::new(task, now);
    task_repository.save_failures_remaining.set(1);
    let mut free_time_manager = TestFreeTimeManager::default();
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();
    let mut exited = false;

    for _attempt in 0..2 {
        if try_exit_interactive(
            &mut stdout,
            &mut task_repository,
            &mut free_time_manager,
            &mut focused_task_id_opt,
            now,
        )
        .unwrap()
        {
            exited = true;
            break;
        }
    }

    assert!(exited);
    assert_eq!(task_repository.save_attempt_count.get(), 2);
    assert_eq!(
        task_repository
            .get_by_id(task_id)
            .unwrap()
            .get_name()
            .unwrap(),
        "再試行中もmemoryに残すtask"
    );
    let output = stdout.into_string();
    assert_eq!(output.matches("[Error]").count(), 1);
}

#[test]
fn test_try_exit_interactive_ctrl_d終了時は帯を表示する() {
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    let task = new_test_task_handle("Ctrl-D終了表示対象").unwrap();
    let task_id = task.get_id().unwrap();
    let _ = task.set_estimated_work_seconds(60 * 60);
    let _ = task.set_start_time(now);
    let _ = task.set_pending_until(now);
    let _ = task.set_orig_status(Status::Pending);
    let mut task_repository = TestTaskRepository::new(task, now);
    let mut free_time_manager = TestFreeTimeManagerForBand;
    let mut focused_task_id_opt = Some(task_id);
    let mut stdout = TestWriter::new();

    let exited = try_exit_interactive(
        &mut stdout,
        &mut task_repository,
        &mut free_time_manager,
        &mut focused_task_id_opt,
        now,
    )
    .unwrap();

    assert!(exited);
    let output = stdout.into_string();
    assert!(strip_ansi_escape_sequences(&output).contains(
        "凡例: # 利用不可  x 経過済み  = 繰返  - 単発  : 余差  . 空き  > 超過  (1文字=15分)"
    ));
    assert!(!output.contains("日          \t空          \t空差"));
}

#[test]
fn task_list_contextは通常と低優先度末尾の行順と対象を保持する() {
    use super::renderer::TaskListRow;
    let now = Local.with_ymd_and_hms(2026, 8, 11, 12, 0, 0).unwrap();
    for (order, expected_names) in [
        (TaskListOrder::ScheduledStartDesc, ["root", "低", "高"]),
        (TaskListOrder::LowPriorityTail, ["高", "低", "root"]),
    ] {
        let root = TaskHandle::with_identity("root", next_test_task_id(), now).unwrap();
        root.set_estimated_work_seconds(0).unwrap();
        for (name, priority) in [("高", 2), ("低", 1)] {
            let task = root.create_as_last_child(TaskAttr::with_identity(name, next_test_task_id(), now));
            task.set_priority(priority).unwrap();
            task.set_estimated_work_seconds(1800).unwrap();
        }
        let mut repository = TestTaskRepository::new(root, now);
        let mut free_time = TestFreeTimeManager::with_free_minutes(600);
        let mut focus = None;
        let mut next_id = || Uuid::nil();
        let mut factory = TaskFactory::new(now, &mut next_id);
        let display = RuntimeTaskTreeCommandContext {
            task_repository: &mut repository,
            free_time_manager: &mut free_time,
            focused_task_id_opt: &mut focus,
            task_factory: &mut factory,
            config: active_config(),
        }.show_task_list(Some("今"), order, false).unwrap();
        let DisplayModel::Sequence(models) = display else { panic!("typed sequence expected") };
        let DisplayModel::TaskList(list) = &models[0] else { panic!("task list expected") };
        let rows = list.rows.iter().filter_map(|row| match row {
            TaskListRow::Task(task) => Some(task), _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(rows.iter().map(|row| row.task_name.as_str()).collect::<Vec<_>>(), expected_names);
        assert!(rows.iter().all(|row| row.estimated_minutes == if row.task_name == "root" { 0 } else { 30 }));
        assert_eq!(list.category_denominator_seconds, 600 * 60);
    }
}
