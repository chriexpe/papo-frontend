//! Owned GIF selection captures a normal outgoing attachment; selection alone never records recent use.

use super::OwnedGifError;
use crate::{ExpressionService, OutgoingAttachment, Uuid};

impl ExpressionService {
    /// Stages an exact owned GIF as an ordinary attachment, without saving a draft or sending.
    /// Private provenance follows the attachment through edits, durable drafts and the queue.
    /// Its eventual confirmed send updates the combined recent history; selection does not.
    /// # Errors
    /// Returns unavailable/revoked owned source, damaged bytes or ordinary outgoing staging failure.
    pub async fn select_owned_gif(&self, id: Uuid) -> Result<OutgoingAttachment, OwnedGifError> {
        let session = self.session.clone();
        super::run(&self.session, async move {
            let store = &session.client.inner.media;
            let origin = store
                .capture_owned(&session, id)
                .await
                .map_err(|error| match error {
                    crate::OutgoingError::NotFound => OwnedGifError::Unavailable,
                    other => other.into(),
                })?;
            let reader = store.open_owned(&origin).await?;
            let staged = session.outgoing().stage_attachment(reader).await?;
            if session.is_closed() {
                return Err(crate::ClientError::Closed.into());
            }
            let filename = crate::media::MediaStore::owned_filename(&origin.gif.title);
            let mut attachment = OutgoingAttachment::from_staged(filename, staged);
            attachment.set_owned_gif_origin(origin);
            Ok(attachment)
        })
        .await
    }
}
