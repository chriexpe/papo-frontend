//! Preparing an attachment ahead of Send: a client starts writing a trim (with anonymizing, when
//! the edit asks) as soon as the person saves the edit, so the tile can show the result and Send
//! need not wait.
//!
//! Owns the handle and its fence: a preparation belongs to one staged original and the bytes one
//! edit writes, and a message takes it only for an edit that writes the same bytes. The work is
//! the enqueue's own (`attachment_edit::edit_staged`), run in the background like a staging copy
//! (`pending`); a message holding it waits as Preparing (`preparing`) and never applies the edit
//! twice. Nothing here survives the process: after a restart the draft holds the original and its
//! edit, and the client prepares again.

use super::{
    ClientError, OutgoingError, OutgoingService, PendingAttachment, StagedAttachment,
    StagingFailure, Uuid,
};
use crate::AttachmentEdit;
use tokio_util::sync::CancellationToken;

/// An edit's bytes being written from a staged original, ahead of Send. Clone it freely; the work
/// stops, and its pins go, once every clone (and every message holding one) is dropped.
#[derive(Clone)]
pub struct PreparedAttachment {
    source: StagedAttachment,
    edit: AttachmentEdit,
    output: PendingAttachment,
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

    /// Resolves once the work has ended (or was abandoned), without keeping it alive: the
    /// handle a client's tile holds stays the only thing that does.
    pub fn ended(&self) -> impl Future<Output = ()> + Send + 'static {
        self.output.ended()
    }

    /// Waits for the work to end.
    /// # Errors
    /// [`StagingFailure::Refused`] for an edit this file cannot take, and the reasons a staging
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
}

impl OutgoingService {
    /// Starts writing `edit`'s bytes from `source` in the background and returns at once.
    ///
    /// For an edit with a trim: the cut, then the keep-list when anonymizing, each result
    /// verified, exactly as an enqueue would write them. The original stays staged and untouched
    /// (the draft keeps it with the edit); the result goes into a message with
    /// [`super::OutgoingAttachment::from_prepared`].
    /// # Errors
    /// [`OutgoingError::InvalidInput`] for an edit without a trim or one that changes pixels,
    /// [`OutgoingError::NotFound`] for another account's file, and a revoked account or closed
    /// client. A file the edit cannot apply to fails later, as [`StagingFailure::Refused`].
    pub fn prepare_attachment(
        &self,
        source: StagedAttachment,
        edit: AttachmentEdit,
    ) -> Result<PreparedAttachment, OutgoingError> {
        self.check()?;
        if source.account() != self.session.account() {
            return Err(OutgoingError::NotFound);
        }
        if edit.trim.is_none() || edit.changes_pixels() {
            return Err(OutgoingError::InvalidInput);
        }
        let token = self.session.inner.tasks.token();
        if self.session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let stop = CancellationToken::new();
        let service = self.clone();
        let original = source.clone();
        let work_stop = stop.clone();
        let output = self.spawn_pending(token, stop, move |_| async move {
            service.ensure().await?;
            let registry = &service.session.client.inner.registry;
            let edited = registry
                .edit_staged(&service.session, &original, edit, Some(work_stop))
                .await?;
            Ok(edited.staged)
        });
        Ok(PreparedAttachment {
            source,
            edit,
            output,
        })
    }
}
