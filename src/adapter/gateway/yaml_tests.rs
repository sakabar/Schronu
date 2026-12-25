#[cfg(test)]
use yaml_rust::YamlLoader;

#[cfg(test)]
use crate::entity::task::assert_task;

#[cfg(test)]
use crate::entity::task::ProjectCategory;

#[cfg(test)]
use crate::application::task_use_case::{complete_task, CompleteTaskInput, TaskFactory};

#[cfg(test)]
use crate::test_support::TestTaskRepository;

#[cfg(test)]
use uuid::uuid;

#[cfg(test)]
fn yaml_test_now() -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 8, 20, 12, 0, 0).unwrap()
}

#[cfg(test)]
fn yaml_encode_test_now() -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 8, 19, 0, 0, 0).unwrap()
}

#[test]
fn 明示nil_uuidはrootとchildのfield_path付きconversion_errorにする() {
    for (yaml, expected_path) in [
        (
            "project:\n  name: root\n  id: 00000000-0000-0000-0000-000000000000\n",
            "project.id",
        ),
        (
            "project:\n  name: root\n  children:\n    - name: child\n      id: 00000000-0000-0000-0000-000000000000\n",
            "project.children[0].id",
        ),
    ] {
        let document = &YamlLoader::load_from_str(yaml).unwrap()[0]["project"];

        let error = yaml_to_task(document, yaml_test_now()).unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("cannot convert project YAML to task: {expected_path}: must not be nil UUID")
        );
    }
}

#[test]
fn id省略時はrootとchildへ従来どおり非nil_uuidを生成する() {
    let document = &YamlLoader::load_from_str(
        "project:\n  name: root\n  children:\n    - name: child\n",
    )
    .unwrap()[0]["project"];

    let root = yaml_to_task(document, yaml_test_now()).unwrap();
    let child = root.get_children().unwrap().into_iter().next().unwrap();

    assert_ne!(root.get_id().unwrap(), Uuid::nil());
    assert_ne!(child.get_id().unwrap(), Uuid::nil());
}

#[cfg(test)]
fn new_test_task_attr(name: &str) -> TaskAttr {
    crate::test_support::new_task_attr_at(name, yaml_encode_test_now())
}

#[cfg(test)]
fn new_test_task_handle(name: &str) -> Result<TaskHandle, TaskTreeError> {
    crate::test_support::new_task_handle_at(name, yaml_encode_test_now())
}

#[test]
fn test_task_to_yaml_正常系1_デフォルトの値と同じ場合は出力しない() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_正常系2_再帰() {
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    let mut task = new_test_task_handle("親タスク1").unwrap();
    task.set_orig_status(Status::Pending).unwrap();
    task.set_pending_until(Local.with_ymd_and_hms(2023, 4, 1, 12, 0, 0).unwrap())
        .unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();

    let mut task_attr_child_1 = new_test_task_attr("子タスク1");
    task_attr_child_1.set_orig_status(Status::Pending);
    task_attr_child_1.set_pending_until(Local.with_ymd_and_hms(2023, 4, 1, 12, 0, 0).unwrap());
    task_attr_child_1.set_create_time(now);
    task_attr_child_1.set_start_time(now);
    let id_child_1: Uuid = uuid!("0aaee735-3e22-4216-8b59-d56d5caf29ee");
    task_attr_child_1.set_id(id_child_1);

    let mut task_attr_child_2 = new_test_task_attr("子タスク2");
    task_attr_child_2.set_orig_status(Status::Pending);
    task_attr_child_2.set_pending_until(Local.with_ymd_and_hms(2023, 4, 1, 12, 0, 0).unwrap());
    task_attr_child_2.set_create_time(now);
    task_attr_child_2.set_start_time(now);
    let id_child_2: Uuid = uuid!("7ffcba2f-80e0-4a44-aee9-d68e0d2d1256");
    task_attr_child_2.set_id(id_child_2);

    task.create_as_last_child(task_attr_child_1);
    task.create_as_last_child(task_attr_child_2);

    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: '親タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
status: pending
pending_until: '2023/04/01 12:00:00'
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
children:
  - name: '子タスク1'
    id: 0aaee735-3e22-4216-8b59-d56d5caf29ee
    status: pending
    pending_until: '2023/04/01 12:00:00'
    create_time: '2023/05/19 01:23:45'
    start_time: '2023/05/19 01:23:45'
  - name: '子タスク2'
    id: 7ffcba2f-80e0-4a44-aee9-d68e0d2d1256
    status: pending
    pending_until: '2023/04/01 12:00:00'
    create_time: '2023/05/19 01:23:45'
    start_time: '2023/05/19 01:23:45'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_snapshot_to_yaml_root限定fieldとchildren順を保つ() {
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    let mut task = new_test_task_handle("親タスク").unwrap();
    task.set_id(uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8"))
        .unwrap();
    task.set_priority(5).unwrap();
    task.set_project_category_opt(Some(ProjectCategory::Sustaining))
        .unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();

    let mut first_child = new_test_task_attr("子タスク1");
    first_child.set_id(uuid!("0aaee735-3e22-4216-8b59-d56d5caf29ee"));
    first_child.set_priority(4);
    first_child.set_project_category_opt(Some(ProjectCategory::Sustaining));
    first_child.set_create_time(now);
    first_child.set_start_time(now);

    let mut second_child = new_test_task_attr("子タスク2");
    second_child.set_id(uuid!("7ffcba2f-80e0-4a44-aee9-d68e0d2d1256"));
    second_child.set_priority(3);
    second_child.set_project_category_opt(Some(ProjectCategory::Sustaining));
    second_child.set_create_time(now);
    second_child.set_start_time(now);

    task.create_as_last_child(first_child);
    task.create_as_last_child(second_child);

    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: '親タスク'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
priority: 5
category: sustaining
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
children:
  - name: '子タスク1'
    id: 0aaee735-3e22-4216-8b59-d56d5caf29ee
    create_time: '2023/05/19 01:23:45'
    start_time: '2023/05/19 01:23:45'
  - name: '子タスク2'
    id: 7ffcba2f-80e0-4a44-aee9-d68e0d2d1256
    create_time: '2023/05/19 01:23:45'
    start_time: '2023/05/19 01:23:45'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_ユニークキー() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_project_category() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_project_category_opt(Some(ProjectCategory::Sustaining))
        .unwrap();
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
category: sustaining
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_project_categoryは子タスクには出力しない() {
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    let mut task = new_test_task_handle("親タスク").unwrap();
    task.set_id(uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8"))
        .unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();

    let mut task_attr_child = new_test_task_attr("子タスク");
    task_attr_child.set_id(uuid!("0aaee735-3e22-4216-8b59-d56d5caf29ee"));
    task_attr_child.set_create_time(now);
    task_attr_child.set_start_time(now);
    task_attr_child.set_project_category_opt(Some(ProjectCategory::Sustaining));

    task.create_as_last_child(task_attr_child);

    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: '親タスク'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
children:
  - name: '子タスク'
    id: 0aaee735-3e22-4216-8b59-d56d5caf29ee
    create_time: '2023/05/19 01:23:45'
    start_time: '2023/05/19 01:23:45'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_is_on_other_side() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_is_on_other_side(true).unwrap();
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
is_on_other_side: true
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_atomic() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_atomic(true).unwrap();
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
atomic: true
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_end_time_opt() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_is_on_other_side(true).unwrap();
    task.set_create_time(Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap())
        .unwrap();
    task.set_start_time(Local.with_ymd_and_hms(2023, 5, 19, 2, 34, 56).unwrap())
        .unwrap();
    task.set_end_time_opt(Some(Local.with_ymd_and_hms(2023, 5, 19, 3, 45, 6).unwrap()))
        .unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
is_on_other_side: true
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 02:34:56'
end_time: '2023/05/19 03:45:06'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_deadline_time_opt() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_is_on_other_side(true).unwrap();
    task.set_create_time(Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap())
        .unwrap();
    task.set_start_time(Local.with_ymd_and_hms(2023, 5, 19, 2, 34, 56).unwrap())
        .unwrap();
    task.set_deadline_time_opt(Some(Local.with_ymd_and_hms(2023, 5, 19, 3, 45, 6).unwrap()))
        .unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
is_on_other_side: true
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 02:34:56'
deadline_time: '2023/05/19 03:45:06'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_estimated_work_seconds() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_is_on_other_side(true).unwrap();
    task.set_create_time(Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap())
        .unwrap();
    task.set_start_time(Local.with_ymd_and_hms(2023, 5, 19, 2, 34, 56).unwrap())
        .unwrap();
    task.set_estimated_work_seconds(1).unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
is_on_other_side: true
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 02:34:56'
estimated_work_seconds: 1
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_actual_work_seconds() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_is_on_other_side(true).unwrap();
    task.set_create_time(Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap())
        .unwrap();
    task.set_start_time(Local.with_ymd_and_hms(2023, 5, 19, 2, 34, 56).unwrap())
        .unwrap();
    task.set_actual_work_seconds(1).unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
is_on_other_side: true
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 02:34:56'
actual_work_seconds: 1
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_repetition_interval() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_repetition_interval_days_opt(Some(7)).unwrap();
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();
    task.set_repetition_start_time_opt(Some(now.time()))
        .unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
repetition_interval_days: 7
repetition_start_time: '01:23:45'
repetition_deadline_time: '05:59:59'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_repetition_anchor_completion() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_repetition_anchor(RepetitionAnchor::Completion)
        .unwrap();
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
repetition_anchor: completion
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_repetition_anchor_deadlineは出力しない() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_repetition_anchor(RepetitionAnchor::Deadline)
        .unwrap();
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_task_to_yaml_days_in_advance() {
    let mut task = new_test_task_handle("タスク1").unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    task.set_id(id).unwrap();
    task.set_days_in_advance(1).unwrap();
    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    task.set_create_time(now).unwrap();
    task.set_start_time(now).unwrap();
    let snapshot = task.snapshot().unwrap();
    let actual = task_snapshot_to_yaml(&snapshot);

    let s = "
name: 'タスク1'
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
create_time: '2023/05/19 01:23:45'
start_time: '2023/05/19 01:23:45'
days_in_advance: 1
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let expected_yaml: &Yaml = &docs[0];

    assert_eq!(&actual, expected_yaml);
}

#[test]
fn test_yaml_to_taskは欠落した生成時刻と開始時刻へoperation時刻を全nodeで共有する() {
    let docs = YamlLoader::load_from_str(
        "
name: 親
children:
  - name: 子
",
    )
    .unwrap();
    let operation_now = Local.with_ymd_and_hms(2000, 1, 1, 0, 0, 0).unwrap();

    let actual = yaml_to_task(&docs[0], operation_now).unwrap();
    let child = actual.get_children().unwrap().remove(0);

    assert_eq!(actual.get_create_time().unwrap(), operation_now);
    assert_eq!(actual.get_start_time().unwrap(), operation_now);
    assert_eq!(child.get_create_time().unwrap(), operation_now);
    assert_eq!(child.get_start_time().unwrap(), operation_now);
}

#[test]
fn test_yaml_to_task_nameの欠落_型違い_空白はpath付きerrorを返す() {
    for (yaml, expected) in [
        ("{}", "project.name: is required"),
        ("name: 42", "project.name: must be a string"),
        ("name: '   '", "project.name: must not be blank"),
    ] {
        let docs = YamlLoader::load_from_str(yaml).unwrap();
        let actual = yaml_to_task(&docs[0], Local::now()).unwrap_err();

        assert_eq!(
            actual.to_string(),
            format!("cannot convert project YAML to task: {expected}")
        );
    }
}

#[test]
fn test_yaml_to_task_childrenが配列でなければerrorを返す() {
    let docs = YamlLoader::load_from_str(
        "
name: '親タスク'
children: '子タスクではない文字列'
",
    )
    .unwrap();

    let actual = yaml_to_task(&docs[0], Local::now());

    assert!(matches!(
        actual,
        Err(YamlConversionError { ref path, ref field, ref reason })
            if path == "project" && field == "children" && reason == "must be an array or null"
    ));
}

#[test]
fn test_yaml_to_task_childがmappingでなければerrorを返す() {
    let docs = YamlLoader::load_from_str(
        "
name: '親タスク'
children:
  - 42
",
    )
    .unwrap();

    let actual = yaml_to_task(&docs[0], Local::now());

    assert!(matches!(
        actual,
        Err(YamlConversionError { ref path, ref field, ref reason })
            if path == "project.children[0]" && field == "node" && reason == "must be a mapping"
    ));
}

#[test]
fn test_yaml_to_task_存在する不正fieldはtask_path付きerrorを返す() {
    let docs = YamlLoader::load_from_str(
        "
name: 親
id: not-a-uuid
children:
  - name: 子
    estimated_work_seconds: -1
",
    )
    .unwrap();

    let actual = yaml_to_task(&docs[0], Local::now()).unwrap_err();

    assert_eq!(
        actual.to_string(),
        "cannot convert project YAML to task: project.id: must be a UUID"
    );
}

#[test]
fn test_yaml_to_task_子の不正fieldは子のpath付きerrorを返す() {
    let docs = YamlLoader::load_from_str(
        "
name: 親
children:
  - name: 子
    estimated_work_seconds: -1
",
    )
    .unwrap();

    let actual = yaml_to_task(&docs[0], Local::now()).unwrap_err();

    assert_eq!(
        actual.to_string(),
        "cannot convert project YAML to task: project.children[0].estimated_work_seconds: must be a non-negative integer"
    );
}

#[test]
fn test_yaml_to_task_duration範囲外の見積秒数は子のpathと演算付きerrorを返す() {
    let docs = YamlLoader::load_from_str(&format!(
        "name: 親\nchildren:\n  - name: 子\n    status: pending\n    deadline_time: '2026/12/31 23:59:59'\n    estimated_work_seconds: {}\n",
        i64::MAX
    ))
    .unwrap();

    let actual = yaml_to_task(&docs[0], yaml_test_now()).unwrap_err();

    assert_eq!(
        actual.to_string(),
        "cannot convert project YAML to task: project.children[0].estimated_work_seconds: deadline_pending_limit duration is outside the supported range"
    );
}

#[test]
fn test_yaml_to_task_日時減算範囲外の見積秒数はpathと演算付きerrorを返す() {
    let docs = YamlLoader::load_from_str(
        "name: 日時境界\nstatus: pending\ndeadline_time: '0000/01/01 00:00:00'\nestimated_work_seconds: 10000000000000\n",
    )
    .unwrap();

    let actual = yaml_to_task(&docs[0], yaml_test_now()).unwrap_err();

    assert_eq!(actual.path, "project");
    assert_eq!(actual.field, "estimated_work_seconds");
    assert!(actual.reason.contains("deadline_pending_limit"));
    assert!(actual.reason.contains("datetime subtraction"));
}

#[test]
fn test_yaml_to_task_存在する型違いと不正enumはerrorを返す() {
    for (yaml, expected) in [
        (
            "name: task\nis_on_other_side: true\natomic: nope",
            "project.atomic: must be a boolean",
        ),
        (
            "name: task\nfixed_start: nope",
            "project.fixed_start: must be a boolean",
        ),
        (
            "name: task\nstatus: unknown",
            "project.status: must be one of todo, pending, done",
        ),
        (
            "name: task\ncategory: unknown",
            "project.category: must be a known category or null",
        ),
        (
            "name: task\nrepetition_anchor: unknown",
            "project.repetition_anchor: must be deadline or completion",
        ),
        (
            "name: task\nrepetition_interval_days: 0",
            "project.repetition_interval_days: must be a positive integer",
        ),
        (
            "name: task\ncreate_time: invalid",
            "project.create_time: must be a valid local datetime in YYYY/MM/DD HH:MM:SS format",
        ),
    ] {
        let docs = YamlLoader::load_from_str(yaml).unwrap();
        let actual = yaml_to_task(&docs[0], Local::now()).unwrap_err();
        assert_eq!(
            actual.to_string(),
            format!("cannot convert project YAML to task: {expected}")
        );
    }
}

#[test]
fn test_yaml_to_task_childrenキーが存在しない場合は空配列として登録されること() {
    let s = "
name: 'タスク1'
status: 'todo'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected.sync_clock(now).unwrap();

    assert!(
        &actual.eq_tree(&expected).expect("data are not borrowed"),
        "actual and expected are not equal"
    );
}

#[test]
fn test_yaml_to_task_childrenキーが存在して空配列の場合() {
    let s = "
name: 'タスク1'
children: []
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected.sync_clock(now).unwrap();

    assert!(
        &actual.eq_tree(&expected).expect("data are not borrowed"),
        "actual and expected are not equal"
    );
}

#[test]
#[allow(non_snake_case)]
fn test_yaml_to_task_statusキーが存在しない場合はTodoとして登録されること() {
    let s = "
name: 'タスク1'
children: []
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected.sync_clock(now).unwrap();

    assert!(
        &actual.eq_tree(&expected).expect("data are not borrowed"),
        "actual and expected are not equal"
    );
}

#[test]
#[allow(non_snake_case)]
fn test_yaml_to_task_statusキーの値が不正な時はerrorを返すこと() {
    let s = "
name: 'タスク1'
status: 'invalid_status'
children: []
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap_err();
    assert_eq!(
        actual.to_string(),
        "cannot convert project YAML to task: project.status: must be one of todo, pending, done"
    );
}

#[test]
fn test_yaml_to_task_childrenキーが存在してnullの場合() {
    let s = "
name: 'タスク1'
status: 'done'
children:
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected.sync_clock(now).unwrap();

    expected.set_orig_status(Status::Done).unwrap();
    assert_task(&actual, &expected);
}

#[test]
fn test_yaml_to_task_priorityキー_正常系() {
    let s = "
name: 'タスク1'
status: 'todo'
priority: 5
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected.set_priority(5).unwrap();
    expected.sync_clock(now).unwrap();

    assert_task(&actual, &expected);
}

#[test]
fn test_yaml_to_task_priorityキー_異常の値の場合はerrorを返すこと() {
    let s = "
name: 'タスク1'
status: 'todo'
priority: 'invalid'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap_err();
    assert_eq!(
        actual.to_string(),
        "cannot convert project YAML to task: project.priority: must be an integer"
    );
}

#[test]
fn test_yaml_to_task_categoryキー_正常系() {
    let s = "
name: 'タスク1'
status: 'todo'
category: sustaining
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected
        .set_project_category_opt(Some(ProjectCategory::Sustaining))
        .unwrap();
    expected.sync_clock(now).unwrap();

    assert_task(&actual, &expected);
}

#[test]
fn test_yaml_to_task_categoryキーがnullの場合はnone() {
    let s = "
name: 'タスク1'
status: 'todo'
category:
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();

    assert_eq!(actual.get_project_category_opt().unwrap(), None);
}

#[test]
fn test_yaml_to_task_categoryキーが存在しない場合はnone() {
    let s = "
name: 'タスク1'
status: 'todo'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();

    assert_eq!(actual.get_project_category_opt().unwrap(), None);
}

#[test]
fn test_yaml_to_task_idキー_正常系() {
    let s = "
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
name: 'タスク1'
status: 'todo'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let mut expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    expected.set_id(id).unwrap();
    expected.sync_clock(now).unwrap();

    assert!(
        &actual.eq_tree(&expected).expect("data are not borrowed"),
        "actual and expected are not equal"
    );

    assert_eq!(&actual.get_id().unwrap(), &expected.get_id().unwrap());
}

#[test]
fn test_yaml_to_task_is_on_other_side_正常系() {
    let s = "
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
name: 'タスク1'
is_on_other_side: true
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let mut expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    expected.set_id(id).unwrap();
    expected.set_is_on_other_side(true).unwrap();
    expected.sync_clock(now).unwrap();

    assert!(
        &actual.eq_tree(&expected).expect("data are not borrowed"),
        "actual and expected are not equal"
    );

    assert_eq!(&actual.get_id().unwrap(), &expected.get_id().unwrap());
}

#[test]
fn test_yaml_to_task_atomic_正常系() {
    let s = "
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
name: 'タスク1'
atomic: true
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let mut expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    expected.set_id(id).unwrap();
    expected.set_atomic(true).unwrap();
    expected.sync_clock(now).unwrap();

    assert!(
        &actual.eq_tree(&expected).expect("data are not borrowed"),
        "actual and expected are not equal"
    );

    assert_eq!(&actual.get_id().unwrap(), &expected.get_id().unwrap());
}

#[test]
fn test_yaml_to_task_atomic未指定ならfalse() {
    let s = "
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
name: 'タスク1'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();

    assert!(!actual.get_atomic().unwrap());
}

#[test]
fn test_yaml_to_task_fixed_start明示値を旧判定式より優先する() {
    let start_time = "2026/08/20 13:00:00";
    let deadline_time = "2026/08/20 13:15:00";
    for (fixed_start, expected) in [("true", true), ("false", false)] {
        let source = format!(
            "name: 'タスク1'\nstart_time: '{start_time}'\ndeadline_time: '{deadline_time}'\nestimated_work_seconds: 900\nfixed_start: {fixed_start}\n"
        );
        let docs = YamlLoader::load_from_str(&source).unwrap();

        let actual = yaml_to_task(&docs[0], yaml_test_now()).unwrap();

        assert_eq!(actual.get_fixed_start().unwrap(), expected);
    }
}

#[test]
fn test_yaml_to_task_fixed_start未指定なら旧約の完全一致式だけで推定する() {
    let matching = YamlLoader::load_from_str(
        "name: '一致'\nstart_time: '2026/08/20 13:00:00'\ndeadline_time: '2026/08/20 13:15:00'\nestimated_work_seconds: 900\n",
    )
    .unwrap();
    let not_matching = YamlLoader::load_from_str(
        "name: '不一致'\nstart_time: '2026/08/20 13:00:00'\ndeadline_time: '2026/08/20 13:15:01'\nestimated_work_seconds: 900\n",
    )
    .unwrap();

    assert!(
        yaml_to_task(&matching[0], yaml_test_now())
            .unwrap()
            .get_fixed_start()
            .unwrap()
    );
    assert!(
        !yaml_to_task(&not_matching[0], yaml_test_now())
            .unwrap()
            .get_fixed_start()
            .unwrap()
    );
}

#[test]
fn test_yaml_to_task_fixed_start旧推定は範囲外の最大見積時間をerrorにする() {
    let source = format!(
        "name: '最大見積'\nstart_time: '2026/08/20 13:00:00'\ndeadline_time: '2026/08/20 13:15:00'\nestimated_work_seconds: {}\n",
        i64::MAX
    );
    let docs = YamlLoader::load_from_str(&source).unwrap();

    let operation_now = Local.with_ymd_and_hms(2026, 8, 20, 13, 0, 0).unwrap();
    let actual = yaml_to_task(&docs[0], operation_now).unwrap_err();

    assert_eq!(actual.path, "project");
    assert_eq!(actual.field, "estimated_work_seconds");
    assert!(actual.reason.contains("deadline_pending_limit"));
    assert!(actual.reason.contains("duration"));
}

#[test]
fn test_task_snapshot_to_yaml_fixed_startの推定済みtrueを確定値として保存する() {
    let docs = YamlLoader::load_from_str(
        "name: '旧約'\nstart_time: '2026/08/20 13:00:00'\ndeadline_time: '2026/08/20 13:15:00'\nestimated_work_seconds: 900\n",
    )
    .unwrap();
    let task = yaml_to_task(&docs[0], yaml_test_now()).unwrap();

    let saved = task_snapshot_to_yaml(&task.snapshot().unwrap());

    assert_eq!(saved["fixed_start"].as_bool(), Some(true));
    let reloaded = yaml_to_task(&saved, yaml_test_now()).unwrap();
    assert!(reloaded.get_fixed_start().unwrap());
}

#[test]
fn test_task_snapshot_to_yaml_fixed_startの明示falseを再推定されないよう保存する() {
    let docs = YamlLoader::load_from_str(
        "name: '通常task'\nstart_time: '2026/08/20 13:00:00'\ndeadline_time: '2026/08/20 13:15:00'\nestimated_work_seconds: 900\nfixed_start: false\n",
    )
    .unwrap();
    let task = yaml_to_task(&docs[0], yaml_test_now()).unwrap();

    let saved = task_snapshot_to_yaml(&task.snapshot().unwrap());

    assert_eq!(saved["fixed_start"].as_bool(), Some(false));
    let reloaded = yaml_to_task(&saved, yaml_test_now()).unwrap();
    assert!(!reloaded.get_fixed_start().unwrap());
}

#[test]
fn test_yaml_to_task_create_time_正常系() {
    let s = "
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
name: 'タスク1'
create_time: '2023/05/19 01:23:45'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let mut expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    expected.set_id(id).unwrap();
    expected.set_create_time(now).unwrap();
    expected.sync_clock(now).unwrap();

    assert!(
        &actual.eq_tree(&expected).expect("data are not borrowed"),
        "actual and expected are not equal"
    );

    assert_eq!(&actual.get_id().unwrap(), &expected.get_id().unwrap());
    assert_eq!(
        &actual.get_create_time().unwrap(),
        &expected.get_create_time().unwrap()
    );
}

#[test]
fn test_yaml_to_task_start_time_正常系() {
    let s = "
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
name: 'タスク1'
start_time: '2023/05/19 01:23:45'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let mut expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    expected.set_id(id).unwrap();
    expected.set_start_time(now).unwrap();
    expected.sync_clock(now).unwrap();

    assert!(
        &actual.eq_tree(&expected).expect("data are not borrowed"),
        "actual and expected are not equal"
    );

    assert_eq!(&actual.get_id().unwrap(), &expected.get_id().unwrap());
    assert_eq!(
        &actual.get_start_time().unwrap(),
        &expected.get_start_time().unwrap()
    );
}

#[test]
fn test_yaml_to_task_end_time_opt_正常系() {
    let s = "
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
name: 'タスク1'
end_time: '2023/05/19 01:23:45'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let mut expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    expected.set_id(id).unwrap();
    expected.set_end_time_opt(Some(now)).unwrap();
    expected.sync_clock(now).unwrap();

    assert!(
        &actual.eq_tree(&expected).expect("data are not borrowed"),
        "actual and expected are not equal"
    );

    assert_eq!(&actual.get_id().unwrap(), &expected.get_id().unwrap());
}

#[test]
fn test_yaml_to_task_deadline_time_opt_正常系() {
    let s = "
id: 67e55044-10b1-426f-9247-bb680e5fe0c8
name: 'タスク1'
deadline_time: '2023/05/19 01:23:45'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local.with_ymd_and_hms(2023, 5, 19, 1, 23, 45).unwrap();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let mut expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    let id: Uuid = uuid!("67e55044-10b1-426f-9247-bb680e5fe0c8");
    expected.set_id(id).unwrap();
    expected.set_deadline_time_opt(Some(now)).unwrap();
    expected.sync_clock(now).unwrap();

    assert!(
        &actual.eq_tree(&expected).expect("data are not borrowed"),
        "actual and expected are not equal"
    );

    assert_eq!(&actual.get_id().unwrap(), &expected.get_id().unwrap());
}

#[test]
fn test_yaml_to_task_estimated_work_secondsキー_正常系() {
    let s = "
name: 'タスク1'
status: 'todo'
estimated_work_seconds: 5
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected.set_estimated_work_seconds(5).unwrap();
    expected.sync_clock(now).unwrap();

    assert_task(&actual, &expected);
}

#[test]
fn test_yaml_to_task_actual_work_secondsキー_正常系() {
    let s = "
name: 'タスク1'
status: 'todo'
actual_work_seconds: 5
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected.set_actual_work_seconds(5).unwrap();
    expected.sync_clock(now).unwrap();

    assert_task(&actual, &expected);
}

#[test]
fn test_yaml_to_task_repetition_interval_daysキー_正常系() {
    let s = "
name: 'タスク1'
status: 'todo'
repetition_interval_days: 7
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected.set_repetition_interval_days_opt(Some(7)).unwrap();

    // 繰り返し親taskでも通常のstatus同期は行える。
    expected.sync_clock(now).unwrap();

    let canonical = task_snapshot_to_yaml(&actual.snapshot().unwrap());
    assert_eq!(canonical["repetition_deadline_time"].as_str(), Some("05:59:59"));

    assert_task(&actual, &expected);
}

#[test]
fn test_yaml_to_task_legacy_repetition_parent_migrates_time_templates() {
    let yaml = YamlLoader::load_from_str(
        "name: routine\nstart_time: '2026/08/20 09:30:00'\ndeadline_time: '2037/12/31 18:45:00'\nrepetition_interval_days: 7\n",
    )
    .unwrap();

    let task = yaml_to_task(&yaml[0], yaml_test_now()).unwrap();
    assert_eq!(task.get_deadline_time_opt().unwrap(), None);
    assert_eq!(task.get_orig_status().unwrap(), Status::Todo);

    let canonical = task_snapshot_to_yaml(&task.snapshot().unwrap());
    assert_eq!(canonical["repetition_start_time"].as_str(), Some("09:30:00"));
    assert_eq!(canonical["repetition_deadline_time"].as_str(), Some("18:45:00"));
    assert!(canonical["deadline_time"].is_badvalue());
}

#[test]
fn test_legacy_repetition_fixed_shape_is_inherited_by_next_occurrence() {
    let yaml = YamlLoader::load_from_str(
        "name: routine\nstart_time: '2026/08/20 09:30:00'\ndeadline_time: '2026/08/20 10:00:00'\nestimated_work_seconds: 1800\nrepetition_interval_days: 7\nchildren:\n  - name: current occurrence\n    deadline_time: '2026/08/20 10:00:00'\n",
    )
    .unwrap();
    let repeating_task = yaml_to_task(&yaml[0], yaml_test_now()).unwrap();
    let current = repeating_task.get_children().unwrap().remove(0);
    let mut repository = TestTaskRepository::new(vec![repeating_task.clone()], yaml_test_now());
    let mut next_id = Uuid::new_v4;
    let mut factory = TaskFactory::new(yaml_test_now(), &mut next_id);

    complete_task(
        &mut repository,
        CompleteTaskInput {
            task_id: current.get_id().unwrap(),
            finished_at: yaml_test_now(),
            additional_actual_work_seconds: 0,
            expected_actual_work_seconds: None,
        },
        &mut factory,
        &mut crate::test_support::TestFreeTimeManager::new(24 * 60),
        crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap();

    assert!(repeating_task.get_fixed_start().unwrap());
    assert_eq!(repeating_task.get_deadline_time_opt().unwrap(), None);
    assert_eq!(
        repeating_task.get_repetition_start_time_opt().unwrap(),
        Some(NaiveTime::from_hms_opt(9, 30, 0).unwrap())
    );
    assert_eq!(
        repeating_task.get_repetition_deadline_time_opt().unwrap(),
        Some(NaiveTime::from_hms_opt(10, 0, 0).unwrap())
    );
    let next = repeating_task
        .get_children()
        .unwrap()
        .into_iter()
        .find(|task| task.get_status().unwrap() != Status::Done)
        .expect("next occurrence");
    assert!(next.get_fixed_start().unwrap());
    assert_eq!(
        next.get_deadline_time_opt().unwrap().unwrap().time(),
        NaiveTime::from_hms_opt(10, 0, 0).unwrap()
    );
}

#[test]
fn test_yaml_to_task_repetition_time_on_non_repetition_task_is_error() {
    let yaml = YamlLoader::load_from_str(
        "name: normal\nrepetition_start_time: '09:30:00'\nrepetition_deadline_time: '18:45:00'\n",
    )
    .unwrap();

    let error = yaml_to_task(&yaml[0], yaml_test_now()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "cannot convert project YAML to task: project.repetition_start_time: requires repetition_interval_days"
    );
}

#[test]
fn test_yaml_to_task_null_repetition_time_on_non_repetition_task_is_error() {
    for field in ["repetition_start_time", "repetition_deadline_time"] {
        let yaml = YamlLoader::load_from_str(&format!("name: normal\n{field}: null\n")).unwrap();

        let error = yaml_to_task(&yaml[0], yaml_test_now()).unwrap_err();

        assert_eq!(
            error.to_string(),
            format!(
                "cannot convert project YAML to task: project.{field}: requires repetition_interval_days"
            )
        );
    }
}

#[test]
fn test_yaml_to_task_new_repetition_times_override_legacy_datetimes() {
    let yaml = YamlLoader::load_from_str(
        "name: routine\nstart_time: '2026/08/20 01:02:03'\ndeadline_time: '2037/12/31 04:05:06'\nrepetition_interval_days: 7\nrepetition_start_time: '09:30:00'\nrepetition_deadline_time: '18:45:00'\n",
    )
    .unwrap();

    let task = yaml_to_task(&yaml[0], yaml_test_now()).unwrap();
    assert_eq!(
        task.get_repetition_start_time_opt().unwrap(),
        Some(NaiveTime::from_hms_opt(9, 30, 0).unwrap())
    );
    assert_eq!(
        task.get_repetition_deadline_time_opt().unwrap(),
        Some(NaiveTime::from_hms_opt(18, 45, 0).unwrap())
    );
    assert_eq!(task.get_deadline_time_opt().unwrap(), None);
}

#[test]
fn test_yaml_to_task_invalid_repetition_time_has_field_error() {
    let yaml = YamlLoader::load_from_str(
        "name: routine\nrepetition_interval_days: 7\nrepetition_start_time: '24:00:00'\n",
    )
    .unwrap();

    let error = yaml_to_task(&yaml[0], yaml_test_now()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "cannot convert project YAML to task: project.repetition_start_time: must be a valid time in HH:MM:SS format"
    );
}

#[test]
fn test_yaml_to_task_repetition_anchor_completionキー_正常系() {
    let s = "
name: 'タスク1'
status: 'todo'
repetition_anchor: completion
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected
        .set_repetition_anchor(RepetitionAnchor::Completion)
        .unwrap();
    expected.sync_clock(now).unwrap();

    assert_task(&actual, &expected);
}

#[test]
fn test_yaml_to_task_repetition_anchor未指定ならdeadline() {
    let s = "
name: 'タスク1'
status: 'todo'
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected
        .set_repetition_anchor(RepetitionAnchor::Deadline)
        .unwrap();
    expected.sync_clock(now).unwrap();

    assert_task(&actual, &expected);
}

#[test]
fn test_yaml_to_task_repetition_anchor不正値ならerror() {
    let s = "
name: 'タスク1'
status: 'todo'
repetition_anchor: invalid
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap_err();
    assert_eq!(actual.to_string(), "cannot convert project YAML to task: project.repetition_anchor: must be deadline or completion");
}

#[test]
fn test_yaml_to_task_days_in_advanceキー_正常系() {
    let s = "
name: 'タスク1'
status: 'todo'
days_in_advance: 1
";

    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();
    let expected = crate::test_support::new_task_handle_at("タスク1", now).unwrap();
    expected.set_days_in_advance(1).unwrap();
    expected.sync_clock(now).unwrap();

    assert_task(&actual, &expected);
}

#[test]
fn test_yaml_to_task_再帰的にパーズできること_親子() {
    let s = "
name: '親タスク'
children:
  - name: '子タスク'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual = yaml_to_task(project_yaml, now).unwrap();

    let parent_task = crate::test_support::new_task_handle_at("親タスク", now).unwrap();
    parent_task.sync_clock(now).unwrap();
    let mut task_attr = crate::test_support::new_task_attr_at("子タスク", now);
    task_attr.sync_clock(now);
    parent_task.create_as_last_child(task_attr);

    assert_task(&actual, &parent_task);
}

#[test]
fn test_yaml_to_task_再帰的にパーズできること_親子孫() {
    let s = "
name: '親タスク'
children:
  - name: '子タスク1'
    children:
      - name: '孫タスク'
  - name: '子タスク2'
";
    let docs = YamlLoader::load_from_str(s).unwrap();
    let project_yaml: &Yaml = &docs[0];

    let now = Local::now();
    let actual_task = yaml_to_task(project_yaml, now).unwrap();

    let parent_task = crate::test_support::new_task_handle_at("親タスク", now).unwrap();
    parent_task.sync_clock(now).unwrap();

    let child_task_1 =
        parent_task.create_as_last_child(crate::test_support::new_task_attr_at("子タスク1", now));
    child_task_1.sync_clock(now).unwrap();

    let grand_child_task =
        child_task_1.create_as_last_child(crate::test_support::new_task_attr_at("孫タスク", now));
    grand_child_task.sync_clock(now).unwrap();

    let child_task_2 =
        parent_task.create_as_last_child(crate::test_support::new_task_attr_at("子タスク2", now));
    child_task_2.sync_clock(now).unwrap();

    assert_task(&actual_task, &grand_child_task);
}

#[test]
fn duration_statistics_round_trip_preserves_unsigned_count_and_fractional_values() {
    let yaml = YamlLoader::load_from_str("name: routine\nrepetition_interval_days: 7").unwrap();
    let task = yaml_to_task(&yaml[0], yaml_test_now()).unwrap();
    assert_eq!(task.duration_statistics().unwrap().values(), (0, 0.0, 0.0));

    let statistics = DurationStatistics::new(u64::MAX, 660.25, 7200.125).unwrap();
    task.set_duration_statistics(statistics).unwrap();
    let encoded = task_snapshot_to_yaml(&task.snapshot().unwrap());
    let mut document = String::new();
    yaml_rust::YamlEmitter::new(&mut document).dump(&encoded).unwrap();
    let decoded = YamlLoader::load_from_str(&document).unwrap();
    let restored = yaml_to_task(&decoded[0], yaml_test_now()).unwrap();
    assert_eq!(restored.duration_statistics().unwrap(), statistics);
}

#[test]
fn duration_statistics_exclusion_round_trips_as_an_optional_boolean() {
    let field = "duration_statistics_excluded";
    for (line, excluded) in [
        (String::new(), false),
        (format!("{field}: false"), false),
        (format!("{field}: true"), true),
    ] {
        let yaml = YamlLoader::load_from_str(&format!("name: completed\nstatus: done\n{line}")).unwrap();
        let task = yaml_to_task(&yaml[0], yaml_test_now()).unwrap();
        assert_eq!(task.duration_statistics_excluded().unwrap(), excluded);
        let encoded = task_snapshot_to_yaml(&task.snapshot().unwrap());
        let expected = if excluded { Yaml::Boolean(true) } else { Yaml::BadValue };
        assert_eq!(encoded[field], expected);
    }
    let yaml = YamlLoader::load_from_str(&format!("name: completed\n{field}: 'true'")).unwrap();
    let error = yaml_to_task(&yaml[0], yaml_test_now()).unwrap_err();
    assert!(error.to_string().contains("duration_statistics_excluded: must be a boolean"));
}

#[test]
fn repetition_duration_updates_round_trip_and_validate_boolean() {
    let field = "repetition_duration_updates_enabled";
    let routine = "name: routine\nrepetition_interval_days: 7";
    for (suffix, enabled) in [
        (String::new(), true),
        (format!("\n{field}: true"), true),
        (format!("\n{field}: false"), false),
    ] {
        let yaml = YamlLoader::load_from_str(&format!("{routine}{suffix}")).unwrap();
        let task = yaml_to_task(&yaml[0], yaml_test_now()).unwrap();
        assert_eq!(task.repetition_duration_updates_enabled().unwrap(), enabled);

        let statistics = DurationStatistics::new(1, 600.0, 0.0).unwrap();
        task.set_duration_statistics(statistics).unwrap();
        let encoded = task_snapshot_to_yaml(&task.snapshot().unwrap());
        if enabled {
            assert_eq!(encoded[field], Yaml::BadValue);
        } else {
            assert_eq!(encoded[field], Yaml::Boolean(false));
        }
        let restored = yaml_to_task(&encoded, yaml_test_now()).unwrap();
        assert_eq!(restored.repetition_duration_updates_enabled().unwrap(), enabled);
        assert_eq!(restored.duration_statistics().unwrap(), statistics);

        restored.set_repetition_interval_days_opt(None).unwrap();
        restored.set_repetition_interval_days_opt(Some(7)).unwrap();
        assert!(restored.repetition_duration_updates_enabled().unwrap());
    }

    for source in [
        format!("{routine}\n{field}: null"),
        format!("{routine}\n{field}: 'false'"),
        format!("name: task\n{field}: false"),
    ] {
        let yaml = YamlLoader::load_from_str(&source).unwrap();
        let error = yaml_to_task(&yaml[0], yaml_test_now()).unwrap_err();
        assert!(error.to_string().contains(field), "{error}");
    }
}

#[test]
fn repetition_skips_roundtrip_and_control_completion_generation() {
    for (anchor, setting, expected_day) in [
        ("deadline", "skipped_occurrence_deadlines:\n  - '2026/08/27 18:00:00'\n  - '2026/09/03 18:00:00'", 10),
        ("completion", "skip_next_occurrence: true", 3),
    ] {
        let yaml = YamlLoader::load_from_str(&format!(
            "name: recurrence source\nrepetition_interval_days: 7\nrepetition_anchor: {anchor}\nrepetition_start_time: '09:00:00'\nrepetition_deadline_time: '18:00:00'\ndays_in_advance: 2\n{setting}\nchildren:\n  - name: current occurrence\n    deadline_time: '2026/08/20 18:00:00'\n"
        )).unwrap();
        let source = yaml_to_task(&yaml[0], yaml_test_now()).unwrap();
        let encoded = task_snapshot_to_yaml(&source.snapshot().unwrap());
        let field = if anchor == "deadline" { "skipped_occurrence_deadlines" } else { "skip_next_occurrence" };
        assert_eq!(encoded[field], yaml[0][field]);
        let source = yaml_to_task(&encoded, yaml_test_now()).unwrap();
        let current = source.get_children().unwrap().remove(0);
        let mut repository = TestTaskRepository::new(vec![source.clone()], yaml_test_now());
        let mut next_id = Uuid::new_v4;
        complete_task(
            &mut repository,
            CompleteTaskInput {
                task_id: current.get_id().unwrap(),
                finished_at: yaml_test_now(),
                additional_actual_work_seconds: 0,
                expected_actual_work_seconds: None,
            },
            &mut TaskFactory::new(yaml_test_now(), &mut next_id),
            &mut crate::test_support::TestFreeTimeManager::new(24 * 60),
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        )
        .unwrap();
        let next = source.get_children().unwrap().into_iter().find(|task| task.get_status().unwrap() != Status::Done).unwrap();
        let deadline = Local.with_ymd_and_hms(2026, 9, expected_day, 18, 0, 0).unwrap();
        assert_eq!(next.get_deadline_time_opt().unwrap(), Some(deadline));
        assert_eq!(next.get_start_time().unwrap(), deadline - Duration::days(2) - Duration::hours(9));
        let encoded = task_snapshot_to_yaml(&source.snapshot().unwrap());
        if anchor == "completion" { assert!(encoded[field].is_badvalue()); }
        else { assert_eq!(encoded[field], yaml[0][field]); }
    }
}

#[test]
fn repetition_skips_reject_invalid_yaml_contracts() {
    for fields in [
        "repetition_anchor: completion\nskipped_occurrence_deadlines: ['2026/08/27 18:00:00']",
        "repetition_anchor: deadline\nskip_next_occurrence: true",
        "repetition_anchor: deadline\nskipped_occurrence_deadlines: ['invalid']",
        "repetition_anchor: completion\nskip_next_occurrence: 1",
    ] {
        let yaml = YamlLoader::load_from_str(&format!("name: recurrence source\nrepetition_interval_days: 7\n{fields}\n")).unwrap();
        assert!(yaml_to_task(&yaml[0], yaml_test_now()).is_err(), "{fields}");
    }
}

#[test]
fn repetition_skips_canonicalize_dates_and_omit_empty_settings() {
    let yaml = YamlLoader::load_from_str("name: recurrence source\nrepetition_interval_days: 7\nskipped_occurrence_deadlines:\n  - '2026/09/03 18:00:00'\n  - '2026/08/27 18:00:00'\n  - '2026/09/03 18:00:00'\n").unwrap();
    let source = yaml_to_task(&yaml[0], yaml_test_now()).unwrap();
    let encoded = task_snapshot_to_yaml(&source.snapshot().unwrap());
    let dates = encoded["skipped_occurrence_deadlines"].as_vec().unwrap().iter().map(|value| value.as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!(dates, ["2026/08/27 18:00:00", "2026/09/03 18:00:00"]);
    source.set_repetition_anchor(RepetitionAnchor::Completion).unwrap();
    source.set_occurrence_skip(None, true).unwrap();
    source.set_occurrence_skip(None, false).unwrap();
    let encoded = task_snapshot_to_yaml(&source.snapshot().unwrap());
    assert!(encoded["skipped_occurrence_deadlines"].is_badvalue());
    assert!(encoded["skip_next_occurrence"].is_badvalue());
}

#[test]
fn 繰返発生基準は旧欠落を06時に復元し明示分精度を往復する() {
    let old = YamlLoader::load_from_str("name: recurrence basis contract\nrepetition_interval_days: 7\n").unwrap();
    let task=yaml_to_task(&old[0],yaml_test_now()).unwrap();
    assert_eq!(task.get_repetition_day_start_time_opt().unwrap(),Some(NaiveTime::from_hms_opt(6,0,0).unwrap()));
    assert_eq!(task.get_repetition_deadline_time_opt().unwrap(),Some(NaiveTime::from_hms_opt(5,59,59).unwrap()));
    task.set_repetition_day_start_time_opt(Some(NaiveTime::from_hms_opt(1,30,0).unwrap())).unwrap();
    let serialized=task_snapshot_to_yaml(&task.snapshot().unwrap());
    let restored=yaml_to_task(&serialized,yaml_test_now()).unwrap();
    assert_eq!(restored.get_repetition_day_start_time_opt().unwrap(),Some(NaiveTime::from_hms_opt(1,30,0).unwrap()));
    assert_eq!(restored.get_repetition_deadline_time_opt().unwrap(),Some(NaiveTime::from_hms_opt(5,59,59).unwrap()));
}

#[test]
fn 繰返発生基準は非繰返と秒精度と不正値を理由付きで拒否する() {
    for suffix in ["repetition_day_start_time: '01:30:00'\n", "repetition_interval_days: 7\nrepetition_day_start_time: '01:30:20'\n", "repetition_interval_days: 7\nrepetition_day_start_time: null\n", "repetition_interval_days: 7\nrepetition_day_start_time: '24:00:00'\n"] {
        let yaml=YamlLoader::load_from_str(&format!("name: invalid basis contract\n{suffix}")).unwrap();
        let error=yaml_to_task(&yaml[0],yaml_test_now()).unwrap_err();
        assert!(error.to_string().contains("repetition_day_start_time"),"{error}");
    }
}
