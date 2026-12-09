//! Explicit attachment ownership over existing staged pins; operation observations stay non-owning.

use super::{
    OperationKind, OutgoingAttachment, OutgoingAttachmentContent, OutgoingError, OutgoingService,
    Uuid,
};

impl OutgoingService {
    /// Captures one current operation attachment for an explicit preview or editing action.
    /// `index` is zero-based in the original message's attachment order. The returned source
    /// stays pinned while a clone is alive, including after the operation is sent or discarded.
    /// Pending preparations retain their original handle and already-applied edit provenance.
    /// Account removal still revokes access; capturing never retargets a replacement account.
    /// # Errors
    /// Returns `NotFound` for an absent operation, non-message operation, missing index or
    /// released source, or the existing account/storage initialization failure.
    pub async fn capture_attachment(
        &self,
        local: Uuid,
        index: usize,
    ) -> Result<OutgoingAttachment, OutgoingError> {
        self.run(move |this| async move {
            this.ensure().await?;
            // Reference deletion and collection already use this guard. Pin before releasing it.
            let _guard = this.session.inner.outgoing.serial.lock().await;
            this.check()?;
            let operation = this.operation(local)?;
            let OperationKind::Message(message) = operation.kind.as_ref() else {
                return Err(OutgoingError::NotFound);
            };
            let attachment = message
                .attachments
                .get(index)
                .ok_or(OutgoingError::NotFound)?;
            this.retain_attachment(attachment).await
        })
        .await
    }

    /// Retains one original attachment while the caller holds the outgoing serial guard.
    /// Loaded durable references have no in-memory pin until an explicit owner acquires one.
    pub(super) async fn retain_attachment(
        &self,
        attachment: &OutgoingAttachment,
    ) -> Result<OutgoingAttachment, OutgoingError> {
        match attachment.content() {
            OutgoingAttachmentContent::Staged(staged) => {
                if staged.account() != self.session.account() {
                    return Err(OutgoingError::NotFound);
                }
                let pin = self.session.inner.outgoing.pin_staged(staged.digest_hex());
                let mut retained = attachment.clone();
                retained.set_staged(staged.clone().pinned(pin));
                self.session
                    .client
                    .inner
                    .media
                    .retain_owned(&self.session, std::slice::from_mut(&mut retained))
                    .await?;
                Ok(retained)
            }
            OutgoingAttachmentContent::Pending(_) => {
                let mut retained = attachment.clone();
                self.session
                    .client
                    .inner
                    .media
                    .retain_owned(&self.session, std::slice::from_mut(&mut retained))
                    .await?;
                Ok(retained)
            }
            _ => Err(OutgoingError::NotFound),
        }
    }
}
