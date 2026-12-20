use super::*;
use crate::adapter::controller::{OfflineOperationDto, OfflineOperationKind};

#[test]
fn repetition_pending_web_completion_persists_availability_online_and_offline() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    for offline in [false, true] {
        let fixture = WebReadServiceFixture::new();
        let (source_id, current_id) = fixture.seed_repetition_task(now);
        let until = now + Duration::minutes(20);
        let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
        repository.reload_if_changed(now).unwrap();
        repository
            .get_by_id(current_id)
            .unwrap()
            .unwrap()
            .set_pending_state(Status::Pending, until)
            .unwrap();
        repository.save().unwrap();
        fs::write(
            &fixture.busy_time_slots,
            weekly_busy_time_slots_yaml(|_| &[("06:00", 90)]),
        )
        .unwrap();
        let mut service = WebService::new(fixture.storage.clone(), fixture.config());
        if offline {
            let request = OfflineOperationDto {
                operation_id: Uuid::new_v4(),
                task_id: current_id,
                kind: OfflineOperationKind::CompleteWithoutRecording,
                started_at_epoch_ms: (now - Duration::minutes(1)).timestamp_millis(),
                ended_at_epoch_ms: now.timestamp_millis(),
                expected_actual_work_seconds: 300,
                expected_estimated_work_seconds: None,
            };
            service
                .sync_offline_operation_at(now, request.clone())
                .unwrap();
            service.sync_offline_operation_at(now, request).unwrap();
        } else {
            service
                .complete_session_at(
                    now,
                    CompleteSessionRequest {
                        task_id: current_id.to_string(),
                        started_at_epoch_ms: (now - Duration::minutes(1)).timestamp_millis(),
                        ended_at_epoch_ms: None,
                        expected_actual_work_seconds: 300,
                        record_elapsed_seconds: false,
                    },
                )
                .unwrap();
        }
        let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
        repository.reload_if_changed(now).unwrap();
        let source = repository.get_by_id(source_id).unwrap().unwrap();
        let current = repository.get_by_id(current_id).unwrap().unwrap();
        assert_eq!(current.get_orig_status().unwrap(), Status::Done);
        assert_eq!(source.get_orig_status().unwrap(), Status::Pending);
        assert_eq!(source.get_pending_until().unwrap(), until);
        assert_eq!(current.get_pending_until().unwrap(), until);
        assert_eq!(source.get_children().unwrap().len(), 2);
        let next = source.get_children().unwrap().pop().unwrap();
        assert_eq!(next.get_orig_status().unwrap(), Status::Pending);
        assert_eq!(
            next.get_pending_until().unwrap(),
            Local.with_ymd_and_hms(2026, 9, 12, 7, 30, 0).unwrap()
        );
        assert_eq!(
            next.get_start_time().unwrap(),
            Local.with_ymd_and_hms(2026, 9, 12, 19, 0, 0).unwrap()
        );
    }
}
