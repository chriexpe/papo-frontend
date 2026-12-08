//! Settles the operation that owns a preparation, preserving its captured revision and budget.

use super::{Resolved, lost};
use crate::outgoing::{
    OperationFailure, OperationState, OutgoingError, OutgoingService, Uuid,
    enqueue::MAX_RETAINED_BYTES,
    persistence::{encode, visible},
};
use rusqlite::params;

const PREPARING_ROW_SQL: &str = "
    SELECT length(payload) FROM operations
    WHERE local_id = ?1 AND server_id = ?2 AND user_id = ?3
      AND state = 'Failed' AND last_error = ?4 AND discarded = 0 AND draft_revision IS ?5";

const RESOLVE_SQL: &str = "
    UPDATE operations
    SET payload = ?1, files = ?2, attachment_bytes = ?3, state = ?4, last_error = ?5
    WHERE local_id = ?6 AND server_id = ?7 AND user_id = ?8
      AND state = 'Failed' AND last_error = ?9 AND discarded = 0";

const RETAINED_BYTES_SQL: &str = "
    SELECT coalesce(sum(length(payload) + attachment_bytes), 0)
    FROM operations
    WHERE server_id = ?1 AND user_id = ?2 AND discarded = 0
      AND (state != 'Sent' OR coalesce(json_extract(result, '$.projected'), 0) = 0)";

impl OutgoingService {
    pub(super) async fn write_outcome(
        &self,
        local: Uuid,
        cancelled: bool,
        outcome: Result<Resolved, OperationFailure>,
        draft_revision: Option<i64>,
    ) -> Result<(), OutgoingError> {
        let session = self.session.clone();
        let lost = lost()?;
        let account = session.account();
        let registry = &self.session.client.inner.registry;
        registry
            .writer
            .write(move |tx| {
                visible(tx, &session)?;
                let keys = (
                    account.server().as_bytes().to_vec(),
                    account.user().as_bytes().to_vec(),
                );
                let previous_payload_bytes: Option<i64> =
                    rusqlite::OptionalExtension::optional(tx.query_row(
                        PREPARING_ROW_SQL,
                        params![local.as_bytes(), keys.0, keys.1, lost, draft_revision],
                        |row| row.get(0),
                    ))?;
                let Some(previous_payload_bytes) = previous_payload_bytes else {
                    return Ok(()); // Discarded or no longer preparing.
                };
                let failed = |failure: OperationFailure| -> Result<(), OutgoingError> {
                    tx.execute(
                        "UPDATE operations SET last_error = ?1 WHERE local_id = ?2",
                        params![encode(&failure)?, local.as_bytes()],
                    )?;
                    Ok(())
                };
                let resolved = match outcome {
                    Ok(resolved) => resolved,
                    Err(failure) => return failed(failure),
                };
                let retained_bytes: i64 =
                    tx.query_row(RETAINED_BYTES_SQL, params![keys.0, keys.1], |row| {
                        row.get(0)
                    })?;
                let added_bytes = i64::try_from(resolved.payload.len())
                    .map_err(|_| OutgoingError::Budget)?
                    .saturating_sub(previous_payload_bytes)
                    .saturating_add(resolved.attachment_bytes);
                if retained_bytes.saturating_add(added_bytes) > MAX_RETAINED_BYTES {
                    return failed(OperationFailure::AttachmentRefused);
                }
                let (state, failure) = if cancelled {
                    (
                        OperationState::Failed,
                        Some(encode(&OperationFailure::Cancelled)?),
                    )
                } else {
                    (OperationState::Queued, None)
                };
                tx.execute(
                    RESOLVE_SQL,
                    params![
                        resolved.payload,
                        encode(&resolved.references)?,
                        resolved.attachment_bytes,
                        state.as_str(),
                        failure,
                        local.as_bytes(),
                        keys.0,
                        keys.1,
                        lost,
                    ],
                )?;
                Ok(())
            })
            .await
    }
}
