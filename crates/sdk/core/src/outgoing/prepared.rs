//! Preparing an attachment ahead of Send: a client starts writing a trim, a size or both (with
//! anonymizing, when the edit asks) as soon as the person saves the edit, so the tile can show
//! the result and Send need not wait.
//!
//! Owns the handle and its fence: a preparation belongs to one staged original and the bytes one
//! edit writes, and a message takes it only for an edit that writes the same bytes. The work is
//! the enqueue's own (`attachment_edit::edit_staged`; a video's or M4A's export through
//! `export`), run in the background like a staging copy (`pending`), with its progress and, once
//! done, its report; a message holding it waits as Preparing (`preparing`) and never applies the
//! edit twice. Nothing here survives the process: after a restart the draft holds the original
//! and its edit, and the client prepares again.

use super::{
    ClientError, OutgoingError, OutgoingMessage, OutgoingService, PendingAttachment,
    PreparedReport, StagedAttachment, StagingFailure, Uuid,
};
use crate::{AttachmentEdit, Registry, Session};
use std::sync::{Arc, OnceLock};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// An edit's bytes being written from a staged original, ahead of Send. Clone it freely; the work
/// stops, and its pins go, once every clone (and every message holding one) is dropped.
#[derive(Clone)]
pub struct PreparedAttachment {
    source: StagedAttachment,
    edit: AttachmentEdit,
    output: PendingAttachment,
    progress: watch::Receiver<u16>,
    report: Arc<OnceLock<PreparedReport>>,
}

impl std::fmt::Debug for PreparedAttachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedAttachment")
            .field("id", &self.output.id())
            .finish_non_exhaustive()
    }
}

impl PreparedAttachment {
    /// A process-local identity, stable for the preparation's life.
    #[must_use]
    pub const fn id(&self) -> Uuid {
        self.output.id()
    }

    /// Whether this is the preparation of `edit` on `source`: the same original, and an edit that
    /// writes the same bytes (it may differ in the name). Any other needs a new preparation.
    #[must_use]
    pub fn is_for(&self, source: &StagedAttachment, edit: &AttachmentEdit) -> bool {
        self.source == *source && self.edit.writes_same_bytes(edit)
    }

    /// The prepared file once the work has ended, without waiting.
    #[must_use]
    pub fn outcome(&self) -> Option<Result<StagedAttachment, StagingFailure>> {
        self.output.outcome()
    }

    /// How far the work has got, in thousandths: whole percents, never backwards. A trim the
    /// SDK writes itself goes from 0 to done at once.
    #[must_use]
    pub fn progress_permille(&self) -> u16 {
        *self.progress.borrow()
    }

    /// What the preparation came to (the part sent, its length, whether it was re-encoded),
    /// once it is ready.
    #[must_use]
    pub fn report(&self) -> Option<PreparedReport> {
        self.report.get().copied()
    }

    /// Resolves once the work has ended (or was abandoned), without keeping it alive: the
    /// handle a client's tile holds stays the only thing that does.
    pub fn ended(&self) -> impl Future<Output = ()> + Send + 'static {
        self.output.ended()
    }

    /// The work's progress steps from now on, for a client to redraw its ring, without keeping
    /// the work alive: the handle a client's tile holds stays the only thing that does.
    #[must_use]
    pub fn steps(&self) -> PreparationSteps {
        let mut progress = self.progress.clone();
        // What is there now is seen: only a later step wakes. A clone would otherwise inherit
        // the handle's never-updated view and wake at once, every time.
        progress.mark_unchanged();
        PreparationSteps {
            progress,
            ended: Some(Box::pin(self.output.ended())),
        }
    }

    /// Waits for the work to end.
    /// # Errors
    /// [`StagingFailure::Refused`] for an edit this file cannot take,
    /// [`StagingFailure::Export`] for an export that produced no file, and the reasons a staging
    /// copy fails.
    pub async fn ready(&self) -> Result<StagedAttachment, StagingFailure> {
        self.output.staged().await
    }

    pub(super) const fn output(&self) -> &PendingAttachment {
        &self.output
    }

    pub(super) const fn edit(&self) -> &AttachmentEdit {
        &self.edit
    }

    pub(super) fn report_cell(&self) -> Arc<OnceLock<PreparedReport>> {
        Arc::clone(&self.report)
    }
}

impl OutgoingService {
    /// Starts writing `edit`'s bytes from `source` in the background and returns at once.
    ///
    /// For an audio trim the SDK cuts (Ogg Opus, WAV, FLAC): the cut, then the keep-list when
    /// anonymizing. For a video's trim or size, or an M4A's trim: the platform's exporter
    /// ([`crate::MediaExporter`]), one export at a time per client, its result staged, then
    /// cleaned when anonymizing. Every result is verified, and measured against the limit and
    /// the edit's size, exactly as an enqueue would write it. The original stays staged and
    /// untouched (the draft keeps it with the edit); the result goes into a message with
    /// [`super::OutgoingAttachment::from_prepared`].
    /// # Errors
    /// [`OutgoingError::InvalidInput`] for an edit that neither trims nor resizes, or one that
    /// changes pixels, [`OutgoingError::NotFound`] for another account's file, and a revoked
    /// account or closed client. A file the edit cannot apply to fails later, as
    /// [`StagingFailure::Refused`] or [`StagingFailure::Export`].
    pub fn prepare_attachment(
        &self,
        source: StagedAttachment,
        edit: AttachmentEdit,
    ) -> Result<PreparedAttachment, OutgoingError> {
        self.check()?;
        if source.account() != self.session.account() {
            return Err(OutgoingError::NotFound);
        }
        if !edit.exports() || edit.changes_pixels() {
            return Err(OutgoingError::InvalidInput);
        }
        let token = self.session.inner.tasks.token();
        if self.session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        // Pinned while the preparation lives: a draft that held the original may be sent and
        // cleared meanwhile, and collection must not take the file being read.
        let pin = self.session.inner.outgoing.pin_staged(source.digest_hex());
        let source = source.pinned(pin);
        let stop = CancellationToken::new();
        let (progress_sender, progress) = watch::channel(0);
        let progress_sender = Arc::new(progress_sender);
        let report = Arc::new(OnceLock::new());
        let service = self.clone();
        let original = source.clone();
        let work_stop = stop.clone();
        let work_report = Arc::clone(&report);
        let output = self.spawn_pending(token, stop, move |_| async move {
            service.ensure().await?;
            let registry = &service.session.client.inner.registry;
            let edited = registry
                .edit_staged(
                    &service.session,
                    &original,
                    edit,
                    super::attachment_edit::Work {
                        stop: Some(work_stop),
                        progress: Some(Arc::clone(&progress_sender)),
                        export: true,
                    },
                )
                .await?;
            if let Some(done) = edited.report {
                let _ = work_report.set(done);
            }
            progress_sender.send_replace(1000);
            Ok(edited.staged)
        });
        Ok(PreparedAttachment {
            source,
            edit,
            output,
            progress,
            report,
        })
    }
}

impl Registry {
    /// Turns each staged attachment whose edit runs through the exporter (a video's trim or
    /// size, an M4A's trim) and has no preparation yet into one, so its message takes the
    /// Preparing path: an export never runs under the queue's serial lock, and a restored draft
    /// sent before its preparation started still waits for it rather than failing.
    pub(super) async fn outgoing_prepare_exports(
        &self,
        session: &Session,
        message: &mut OutgoingMessage,
    ) -> Result<(), OutgoingError> {
        for attachment in &mut message.attachments {
            if attachment.prepared_edit().is_some() || !attachment.edit().exports() {
                continue;
            }
            let Some(staged) = attachment.staged().cloned() else {
                continue;
            };
            let edit = *attachment.edit();
            if !self.exports_through_tools(session, &staged, edit).await? {
                continue;
            }
            let service = OutgoingService {
                session: session.clone(),
            };
            let prepared = service.prepare_attachment(staged, edit)?;
            attachment.set_prepared(&prepared);
        }
        Ok(())
    }
}

/// A preparation's progress steps, watched without keeping it alive
/// ([`PreparedAttachment::steps`]).
pub struct PreparationSteps {
    progress: watch::Receiver<u16>,
    /// Until the work ends; then every wait says so at once.
    ended: Option<std::pin::Pin<Box<dyn Future<Output = ()> + Send>>>,
}

impl std::fmt::Debug for PreparationSteps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparationSteps")
            .field("ended", &self.ended.is_none())
            .finish_non_exhaustive()
    }
}

impl PreparationSteps {
    /// Waits for the next step: `true` at a step (read
    /// [`PreparedAttachment::progress_permille`]), `false` once the work has ended or was
    /// abandoned, then always.
    pub async fn next(&mut self) -> bool {
        let Self { progress, ended } = self;
        let Some(end) = ended.as_mut() else {
            return false;
        };
        tokio::select! {
            // A step; once the progress is gone (the work ended), only the end wakes.
            Ok(()) = progress.changed() => true,
            () = end => {
                *ended = None;
                false
            }
        }
    }
}
