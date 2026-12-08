//! One editor's ordered autosaves and atomic transfer of its live composition into the outbox.

use super::{
    Draft, DraftBody, EnqueueSource, OperationKind, OutgoingError, OutgoingMessage, OutgoingService,
};
use crate::{UnixMicros, Uuid};
use std::sync::Arc;
use tokio::sync::Mutex;

/// One channel editor, scoped to its original account session. Retain one handle for the
/// editor's lifetime and share its clones across loads, debounced saves and sends.
#[derive(Clone)]
pub struct ComposerDraft {
    queue: OutgoingService,
    channel: Uuid,
    position: Arc<Mutex<Position>>,
}

#[derive(Default)]
struct Position {
    /// Highest editor sequence whose effects on the durable draft have landed.
    landed: Option<u64>,
    /// The optimistic durable revision observed or written by this editor. Zero means absent.
    revision: Option<u64>,
}

impl Position {
    fn supersedes(&self, sequence: u64) -> bool {
        self.landed.is_none_or(|last| sequence > last)
    }

    async fn revision(
        &mut self,
        queue: &OutgoingService,
        channel: Uuid,
    ) -> Result<u64, OutgoingError> {
        if let Some(revision) = self.revision {
            return Ok(revision);
        }
        let revision = queue
            .read_draft(channel)
            .await?
            .map_or(0, |draft| draft.revision);
        self.revision = Some(revision);
        Ok(revision)
    }
}

impl OutgoingService {
    /// Opens a writer for one channel. Each writer has an independent optimistic revision.
    #[must_use]
    pub fn composer(&self, channel: Uuid) -> ComposerDraft {
        ComposerDraft {
            queue: self.clone(),
            channel,
            position: Arc::default(),
        }
    }
}

impl ComposerDraft {
    /// True once this writer's session has been revoked or closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.queue.session.is_closed()
    }

    /// Reads the durable draft and adopts its revision. Call this again to resolve a stale
    /// revision after another editor has changed the stored draft.
    /// # Errors
    /// Returns account, attachment or storage failures.
    pub async fn load(&self) -> Result<Option<Draft>, OutgoingError> {
        let mut position = self.position.lock().await;
        let draft = self.queue.draft(self.channel).await?;
        position.revision = Some(draft.as_ref().map_or(0, |draft| draft.revision));
        Ok(draft)
    }

    /// Saves the live composition. Supply increasing editor sequences assigned when each edit
    /// or send takes place. A superseded autosave is a successful no-op.
    /// # Errors
    /// Returns stale revision, invalid draft, account or storage failures.
    pub async fn save(
        &self,
        sequence: u64,
        body: DraftBody,
        at: UnixMicros,
    ) -> Result<(), OutgoingError> {
        let writer = self.clone();
        self.queue
            .run(move |queue| async move {
                let mut position = writer.position.lock().await;
                if position.supersedes(sequence) {
                    let expected = position.revision(&queue, writer.channel).await?;
                    let revision = queue
                        .write_draft(writer.channel, body, at, Some(expected))
                        .await?;
                    position.revision = Some(revision);
                    position.landed = Some(sequence);
                }
                Ok(())
            })
            .await
    }

    /// Transfers the live message and its pending or prepared files to the outbox. The FULL
    /// admission commit clears only this editor's observed draft revision. If a newer edit
    /// has already landed, this send leaves it alone. Admission failure leaves the draft
    /// available to the editor. After admission, Failed and Unknown belong to the outbox.
    /// A failure classified [`super::AdmissionFailure::Reconcile`] is settled with
    /// [`OutgoingService::reconcile_admission`] for the same `local`.
    /// # Errors
    /// Returns stale revision, duplicate operation ID, invalid input, budget or storage failures.
    pub async fn send(
        &self,
        sequence: u64,
        local: Uuid,
        message: OutgoingMessage,
        at: UnixMicros,
    ) -> Result<(), OutgoingError> {
        let writer = self.clone();
        let attempt = super::admission_failure::AdmissionAttempt::begin(&self.queue.session, local);
        self.queue
            .run(move |queue| async move {
                let _attempt = attempt;
                let mut position = writer.position.lock().await;
                if !position.supersedes(sequence) {
                    let source = EnqueueSource::Kind(Box::new(OperationKind::Message(message)));
                    return queue
                        .admit_source(writer.channel, local, source, at, None)
                        .await;
                }
                let revision = position.revision(&queue, writer.channel).await?;
                queue
                    .admit_source(
                        writer.channel,
                        local,
                        EnqueueSource::Composer {
                            message: Box::new(message),
                            revision,
                        },
                        at,
                        None,
                    )
                    .await?;
                // A cleared draft keeps an empty tombstone; an absent draft stays absent.
                if revision != 0 {
                    position.revision = Some(revision + 1);
                }
                position.landed = Some(sequence);
                Ok(())
            })
            .await
    }
}
