//! Shared failed/unknown reaction selection from the original SDK outbox image.

use crate::{
    outgoing::FfiOutgoing, outgoing_errors::FfiOutgoingError, outgoing_records::FfiOperation,
};

#[uniffi::export]
impl FfiOutgoing {
    /// Selects the shared failed/unknown reaction rows for contextual native feedback.
    ///
    /// Captures one current SDK image and returns metadata-only operation observations. The
    /// native consumer chooses when to show feedback and explicitly discard these identities;
    /// this method never discards, retries, or changes an ambiguous outcome automatically.
    /// # Errors
    /// Returns the original account's durable outbox initialization or lifecycle failure.
    pub async fn unresolved_reactions(&self) -> Result<Vec<FfiOperation>, FfiOutgoingError> {
        let source = self.inner.subscribe().await?;
        let operations = {
            let snapshot = source.borrow();
            papo_sdk_ui::unresolved_reactions(&snapshot)
                .map(Into::into)
                .collect()
        };
        Ok(operations)
    }
}
