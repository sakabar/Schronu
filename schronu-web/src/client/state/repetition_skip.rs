use super::session_state::keeps_safety_marker;
use super::*;
use crate::RepetitionSkipRequest;

impl ClientState {
    pub fn request_repetition_skip<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        request: RepetitionSkipRequest,
    ) -> ClientEffect {
        if self.sessions.mutation_globally_blocked
            || !self.sessions.pending_mutations.is_empty()
            || self.read.pending_repetition_skip.is_some()
            || self.read.pending_defer_task.is_some()
            || self.read.pending_create_task.is_some()
        {
            return ClientEffect::None;
        }
        let Some(request_id) = self.allocate_read_request_id() else {
            return ClientEffect::None;
        };
        if self.sessions.mutation_safety.arm(storage).is_err() {
            self.record_local_result(Some(&request.source_task_id), false);
            return ClientEffect::None;
        }
        self.read.pending_repetition_skip = Some((request_id, request.clone()));
        ClientEffect::SetRepetitionSkip {
            request_id,
            request,
        }
    }

    pub fn apply_repetition_skip_result<S: KeyValueStorage>(
        &mut self,
        storage: &S,
        request_id: u64,
        result: Result<ServerSnapshot, ServerFailure>,
    ) -> ClientEffect {
        let Some((expected_id, request)) = self.read.pending_repetition_skip.take() else {
            return ClientEffect::None;
        };
        if expected_id != request_id {
            self.read.pending_repetition_skip = Some((expected_id, request));
            return ClientEffect::None;
        }
        let invocation = ServerActionInvocation::SetRepetitionSkip(request.clone());
        match result {
            Ok(snapshot) => {
                self.record_server_success(invocation);
                self.load.latest_request_id = None;
                self.load.loading = false;
                if let Some(source) = self
                    .load
                    .repetition_skip_sources
                    .iter_mut()
                    .find(|source| source.source_task_id == request.source_task_id)
                {
                    if let Some(deadline) = request.deadline_epoch_ms {
                        source
                            .skipped_deadline_epoch_ms
                            .retain(|value| *value != deadline);
                        if request.skipped {
                            source.skipped_deadline_epoch_ms.push(deadline);
                            source.skipped_deadline_epoch_ms.sort_unstable();
                        }
                    } else {
                        source.skip_next_occurrence = request.skipped;
                    }
                    source.first_projected_deadline_epoch_ms = None;
                }
                // Remove only this occurrence, including all of its split segments.
                if request.skipped {
                    let deadline = request
                        .deadline_epoch_ms
                        .or(request.expected_first_deadline_epoch_ms);
                    self.read.scheduled_rows.retain(|row| {
                        row.occurrence
                            .projected_identity()
                            .is_none_or(|(id, value)| {
                                id.to_string() != request.source_task_id || Some(value) != deadline
                            })
                    });
                }
                if !self.finish_mutation_safety(storage, false) {
                    self.sessions.mutation_globally_blocked = true;
                }
                self.apply_mutation_snapshot_and_request_list(snapshot)
            }
            Err(error) => {
                let keep_safety = keeps_safety_marker(&error);
                self.finish_failed_mutation(&request.source_task_id, invocation, error);
                if !self.finish_mutation_safety(storage, keep_safety) && !keep_safety {
                    self.sessions.mutation_globally_blocked = true;
                }
                ClientEffect::None
            }
        }
    }
}
