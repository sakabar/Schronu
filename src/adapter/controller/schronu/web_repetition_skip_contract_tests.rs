use super::*;
use crate::entity::task::RepetitionAnchor;

#[test]
fn repetition_skip_deadline_updates_projection_load_and_persisted_generation() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let (source_id, current_id) = fixture.seed_repetition_task(now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let baseline = service.load_band_at(now).unwrap();
    let first = Local.with_ymd_and_hms(2026, 9, 12, 20, 0, 0).unwrap();
    let second = first + Duration::days(7);
    for deadline in [first, second] {
        service
            .set_repetition_skip_at(now, source_id, Some(deadline), None, None, true)
            .unwrap();
    }
    // A repeated request leaves the same saved exception set.
    service
        .set_repetition_skip_at(now, source_id, Some(first), None, None, true)
        .unwrap();
    let load = service.load_band_at(now).unwrap();
    let saved = &load.data.repetition_skip_sources[0];
    assert_eq!(
        saved.skipped_deadline_epoch_ms,
        vec![first.timestamp_millis(), second.timestamp_millis()]
    );
    assert!(
        load.data.routine_load.rows[0].total_work_seconds
            < baseline.data.routine_load.rows[0].total_work_seconds
    );
    let all = service.list_all_tasks_at(now, None).unwrap();
    assert!(all
        .data
        .rows
        .iter()
        .filter(|row| row.occurrence.source_task_id() == Some(source_id))
        .all(
            |row| row.deadline_epoch_ms != Some(first.timestamp_millis())
                && row.deadline_epoch_ms != Some(second.timestamp_millis())
        ));
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    service
        .complete_session_at(
            now,
            CompleteSessionRequest {
                task_id: current_id.to_string(),
                started_at_epoch_ms: i64::MAX,
                ended_at_epoch_ms: None,
                expected_actual_work_seconds: 300,
                record_elapsed_seconds: false,
            },
        )
        .unwrap();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    let source = repository.get_by_id(source_id).unwrap().unwrap();
    let next = source
        .get_children()
        .unwrap()
        .into_iter()
        .find(|child| child.get_orig_status().unwrap() != Status::Done)
        .unwrap();
    assert_eq!(
        next.get_deadline_time_opt().unwrap(),
        Some(second + Duration::days(7))
    );
    assert_eq!(source.skipped_occurrence_deadlines().unwrap().len(), 2);
    service
        .set_repetition_skip_at(now, source_id, Some(first), None, None, false)
        .unwrap();
    assert_eq!(
        service
            .load_band_at(now)
            .unwrap()
            .data
            .repetition_skip_sources[0]
            .skipped_deadline_epoch_ms,
        vec![second.timestamp_millis()]
    );
}

#[test]
fn repetition_skip_completion_uses_actual_completion_and_consumes_once() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let (source_id, current_id) = fixture.seed_repetition_task(now);
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    repository
        .get_by_id(source_id)
        .unwrap()
        .unwrap()
        .set_repetition_anchor(RepetitionAnchor::Completion)
        .unwrap();
    repository.save().unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let token = service
        .load_band_at(now)
        .unwrap()
        .data
        .repetition_skip_sources[0]
        .generation_token
        .clone();
    let first = Local.with_ymd_and_hms(2026, 9, 12, 20, 0, 0).unwrap();
    service
        .set_repetition_skip_at(now, source_id, None, Some(first), Some(token.clone()), true)
        .unwrap();
    let source = service
        .load_band_at(now)
        .unwrap()
        .data
        .repetition_skip_sources
        .remove(0);
    assert!(source.skip_next_occurrence);
    assert_eq!(
        source.first_projected_deadline_epoch_ms,
        Some((first + Duration::days(7)).timestamp_millis())
    );
    let finished = now + Duration::days(1);
    service
        .complete_session_at(
            finished,
            CompleteSessionRequest {
                task_id: current_id.to_string(),
                started_at_epoch_ms: i64::MAX,
                ended_at_epoch_ms: None,
                expected_actual_work_seconds: 300,
                record_elapsed_seconds: false,
            },
        )
        .unwrap();
    repository.reload_if_changed(finished).unwrap();
    let source = repository.get_by_id(source_id).unwrap().unwrap();
    assert!(!source.skip_next_occurrence().unwrap());
    let next = source
        .get_children()
        .unwrap()
        .into_iter()
        .find(|child| child.get_orig_status().unwrap() != Status::Done)
        .unwrap();
    assert_eq!(
        next.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 9, 20, 20, 0, 0).unwrap())
    );
    // A stale set request cannot re-arm the consumed reservation.
    assert!(service
        .set_repetition_skip_at(
            finished,
            source_id,
            None,
            Some(first),
            Some(token.clone()),
            true
        )
        .is_err());
}

#[test]
fn repetition_skip_save_failure_rolls_back_and_allows_retry() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let (source_id, _) = fixture.seed_repetition_task(now);
    let before = fixture.persisted_bytes();
    let deadline = Local.with_ymd_and_hms(2026, 9, 12, 20, 0, 0).unwrap();
    let io = Arc::new(RecordingIo::new(vec![FaultRule {
        operation: RecordingOperation::CreateDirectory,
        path_matcher: PathMatcher::FileName(".schronu-transactions"),
        occurrence: 1,
        error_kind: std::io::ErrorKind::Other,
        error_message: "injected pre-commit failure",
    }]));
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    service.set_mutation_repository_factory(move |path| {
        TaskRepository::new_with_storage_transaction_io(path, io.clone())
    });
    assert!(matches!(
        service.set_repetition_skip_at(now, source_id, Some(deadline), None, None, true),
        Err(WebReadError::RepositorySaveFailed(_))
    ));
    assert_eq!(fixture.persisted_bytes(), before);
    assert!(service
        .load_band_at(now)
        .unwrap()
        .data
        .repetition_skip_sources[0]
        .skipped_deadline_epoch_ms
        .is_empty());
    service
        .set_repetition_skip_at(now, source_id, Some(deadline), None, None, true)
        .unwrap();
    assert_eq!(
        service
            .load_band_at(now)
            .unwrap()
            .data
            .repetition_skip_sources[0]
            .skipped_deadline_epoch_ms,
        vec![deadline.timestamp_millis()]
    );
}

#[test]
fn repetition_skip_stale_reservation_is_rejected_when_another_occurrence_completes() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let (source_id, _) = fixture.seed_repetition_task(now);
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    let source = repository.get_by_id(source_id).unwrap().unwrap();
    source
        .set_repetition_anchor(RepetitionAnchor::Completion)
        .unwrap();
    let other_id = Uuid::new_v4();
    let other = source
        .create_child(TaskAttr::with_identity(
            "parallel occurrence",
            other_id,
            now,
        ))
        .unwrap();
    other
        .set_deadline_time_opt(Some(now + Duration::days(2)))
        .unwrap();
    repository.save().unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let initial = service
        .load_band_at(now)
        .unwrap()
        .data
        .repetition_skip_sources
        .remove(0);
    let first = initial.first_projected_deadline_epoch_ms.map(|ms| {
        chrono::DateTime::from_timestamp_millis(ms)
            .unwrap()
            .with_timezone(&Local)
    });
    service
        .set_repetition_skip_at(
            now,
            source_id,
            None,
            first,
            Some(initial.generation_token.clone()),
            true,
        )
        .unwrap();
    service
        .complete_session_at(
            now,
            CompleteSessionRequest {
                task_id: other_id.to_string(),
                started_at_epoch_ms: i64::MAX,
                ended_at_epoch_ms: None,
                expected_actual_work_seconds: 0,
                record_elapsed_seconds: false,
            },
        )
        .unwrap();
    let latest = service
        .load_band_at(now)
        .unwrap()
        .data
        .repetition_skip_sources
        .remove(0);
    assert_eq!(
        latest.first_projected_deadline_epoch_ms,
        initial.first_projected_deadline_epoch_ms
    );
    assert_ne!(latest.generation_token, initial.generation_token);
    assert!(service
        .set_repetition_skip_at(
            now,
            source_id,
            None,
            first,
            Some(initial.generation_token),
            true
        )
        .is_err());
}

#[test]
fn repetition_skip_completion_failure_preserves_reservation_until_commit() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let (source_id, current_id) = fixture.seed_repetition_task(now);
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    repository
        .get_by_id(source_id)
        .unwrap()
        .unwrap()
        .set_repetition_anchor(RepetitionAnchor::Completion)
        .unwrap();
    repository.save().unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let initial = service
        .load_band_at(now)
        .unwrap()
        .data
        .repetition_skip_sources
        .remove(0);
    let first = initial.first_projected_deadline_epoch_ms.map(|ms| {
        chrono::DateTime::from_timestamp_millis(ms)
            .unwrap()
            .with_timezone(&Local)
    });
    service
        .set_repetition_skip_at(
            now,
            source_id,
            None,
            first,
            Some(initial.generation_token),
            true,
        )
        .unwrap();
    let before = fixture.persisted_bytes();
    let io = Arc::new(RecordingIo::new(vec![FaultRule {
        operation: RecordingOperation::CreateDirectory,
        path_matcher: PathMatcher::FileName(".schronu-transactions"),
        occurrence: 1,
        error_kind: std::io::ErrorKind::Other,
        error_message: "injected pre-commit failure",
    }]));
    service.set_mutation_repository_factory(move |path| {
        TaskRepository::new_with_storage_transaction_io(path, io.clone())
    });
    let request = CompleteSessionRequest {
        task_id: current_id.to_string(),
        started_at_epoch_ms: i64::MAX,
        ended_at_epoch_ms: None,
        expected_actual_work_seconds: 300,
        record_elapsed_seconds: false,
    };
    assert!(matches!(
        service.complete_session_at(now, request.clone()),
        Err(WebReadError::RepositorySaveFailed(_))
    ));
    assert_eq!(fixture.persisted_bytes(), before);
    assert!(
        service
            .load_band_at(now)
            .unwrap()
            .data
            .repetition_skip_sources[0]
            .skip_next_occurrence
    );
    service.complete_session_at(now, request).unwrap();
    assert!(
        !service
            .load_band_at(now)
            .unwrap()
            .data
            .repetition_skip_sources[0]
            .skip_next_occurrence
    );
}
