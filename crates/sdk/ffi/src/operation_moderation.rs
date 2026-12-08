//! Typed account operations; the shared SDK owns dispatch, authorization and refresh semantics.

use crate::{
    identity::parse_uuid,
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operations::FfiOperations,
};

#[uniffi::export]
impl FfiOperations {
    /// Sets ban state using the authoritative path identity. Backend owner protection still applies.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn set_banned(
        &self,
        user_id: String,
        banned: bool,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner.set_banned(parse_uuid(&user_id)?, banned).await?,
            |value| FfiOperationValue::Generic {
                value: value.into(),
            },
        ))
    }
    /// Deletes one message through the ordinary authenticated endpoint.
    /// Channel-owner privileges never substitute for the backend's DM or external-author rules.
    /// The supplied channel scopes local canonical deletion after acknowledgment.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn moderate_delete_message(
        &self,
        channel_id: String,
        message_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .moderate_delete_message(parse_uuid(&channel_id)?, parse_uuid(&message_id)?)
                .await?,
            |()| FfiOperationValue::Empty,
        ))
    }
}
