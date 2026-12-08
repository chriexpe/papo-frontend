//! Incremental delivery of the existing committed outbox, with progress isolated from payload copies.
//!
//! The SDK owns order, immutable operation identities, coalescing and durability. This adapter
//! remembers only its previous observed image to encode list edits; it has no worker or queue.

use eyeball_im::VectorDiff;
use futures_util::{Stream, stream};
use imbl::Vector;
use papo_sdk::{Operation, OutgoingError, OutgoingService, OutgoingSnapshot};
use std::{pin::Pin, sync::Arc};

/// A batch derived from two consecutive observations of the SDK's coalesced committed image.
pub struct OutgoingListUpdate {
    /// Exact source image: account, publication, progress and fault belong to these edits.
    pub snapshot: Arc<OutgoingSnapshot>,
    /// Changed operation payloads only. A progress-only publication carries no operation edits.
    pub diffs: Vec<VectorDiff<Arc<Operation>>>,
}

/// Atomic initial image followed by bounded, pull-driven list changes.
pub struct OutgoingListSubscription {
    /// Initial image captured from the same receiver used by the following stream.
    pub snapshot: Arc<OutgoingSnapshot>,
    /// Sequential edits; source lag coalesces through the SDK watch before diffing.
    pub stream: Pin<Box<dyn Stream<Item = OutgoingListUpdate> + Send>>,
}

/// Shared consumer adapter for clients unable to share the SDK's cheap immutable Arc vectors.
#[derive(Clone)]
pub struct OutgoingListService {
    source: OutgoingService,
}

impl OutgoingListService {
    /// Reuses the exact account-scoped outbox; no new queue or session lookup is created.
    #[must_use]
    pub const fn new(source: OutgoingService) -> Self {
        Self { source }
    }

    /// Captures initial state and its continuation without a registration gap.
    /// # Errors
    /// Retains SDK session/storage failures while opening the committed outbox.
    pub async fn subscribe(&self) -> Result<OutgoingListSubscription, OutgoingError> {
        let mut receiver = self.source.subscribe().await?;
        let snapshot = Arc::clone(&receiver.borrow_and_update());
        let previous = Arc::clone(&snapshot);
        let stream = stream::unfold(
            (receiver, previous),
            |(mut receiver, previous)| async move {
                receiver.changed().await.ok()?;
                let snapshot = Arc::clone(&receiver.borrow_and_update());
                let diffs = changes(&previous, &snapshot);
                Some((
                    OutgoingListUpdate {
                        snapshot: Arc::clone(&snapshot),
                        diffs,
                    },
                    (receiver, snapshot),
                ))
            },
        );
        Ok(OutgoingListSubscription {
            snapshot,
            stream: Box::pin(stream),
        })
    }
}

fn changes(
    previous: &OutgoingSnapshot,
    next: &OutgoingSnapshot,
) -> Vec<VectorDiff<Arc<Operation>>> {
    if previous.account == next.account
        && previous.operations.len() == next.operations.len()
        && previous
            .operations
            .iter()
            .zip(&next.operations)
            .all(|(left, right)| Arc::ptr_eq(left, right))
    {
        return Vec::new();
    }
    let next_items: Vector<_> = next.operations.iter().cloned().collect();
    if previous.account != next.account {
        return vec![VectorDiff::Reset { values: next_items }];
    }
    let previous_items = previous.operations.iter().cloned().collect();
    crate::list_diff::between_by(
        &previous_items,
        &next_items,
        |operation| operation.id,
        Arc::ptr_eq,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use papo_sdk::{
        AccountId, OperationKind, OperationState, OutgoingMessage, ServerAddress, UploadProgress,
        Uuid,
    };

    fn snapshot() -> OutgoingSnapshot {
        let account = AccountId::new(
            ServerAddress::parse("https://outgoing.invalid")
                .unwrap()
                .id(),
            Uuid::from_u128(1),
        );
        let operation = |id| {
            Arc::new(Operation {
                id: Uuid::from_u128(id),
                channel_id: Uuid::from_u128(9),
                kind: Arc::new(OperationKind::Message(OutgoingMessage {
                    content: "bounded fixture".into(),
                    ..Default::default()
                })),
                state: OperationState::Sending,
                attempts: 1,
                depends_on: None,
                failure: None,
                message_id: None,
                history_projected: false,
                message: None,
                created_at_us: 0,
            })
        };
        OutgoingSnapshot {
            account: Some(account),
            version: 1,
            operations: vec![operation(2), operation(3)],
            upload_progress: None,
            fault: None,
        }
    }

    #[test]
    fn progress_only_publication_marshals_no_unchanged_operation_payloads() {
        let previous = snapshot();
        let mut next = previous.clone();
        next.version += 1;
        next.upload_progress = Some(UploadProgress {
            account: previous.account.unwrap(),
            operation_id: previous.operations[0].id,
            bytes_uploaded: 8,
            total_bytes: 16,
        });
        assert!(changes(&previous, &next).is_empty());
    }

    #[test]
    fn changed_receipt_replaces_only_its_native_identity() {
        let previous = snapshot();
        let mut next = previous.clone();
        next.version += 1;
        let mut sent = (*next.operations[0]).clone();
        sent.state = OperationState::Sent;
        next.operations[0] = Arc::new(sent);
        let edits = changes(&previous, &next);
        assert!(matches!(
            edits.as_slice(),
            [VectorDiff::Set { index: 0, .. }]
        ));
        let mut applied: Vector<_> = previous.operations.iter().cloned().collect();
        for edit in edits {
            edit.apply(&mut applied);
        }
        assert!(Arc::ptr_eq(&applied[0], &next.operations[0]));
        assert!(Arc::ptr_eq(&applied[1], &previous.operations[1]));
    }

    #[test]
    fn account_closure_resets_the_list_without_preserving_foreign_rows() {
        let previous = snapshot();
        let next = OutgoingSnapshot {
            account: None,
            version: 2,
            operations: Vec::new(),
            upload_progress: None,
            fault: None,
        };
        assert!(
            matches!(changes(&previous, &next).as_slice(), [VectorDiff::Reset { values }] if values.is_empty())
        );
    }
}
