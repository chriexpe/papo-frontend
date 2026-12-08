//! SDK-bounded ordered batches retain each individual acknowledgment or unknown outcome.

use crate::{
    identity::parse_uuid,
    operation_result::{FfiOperationError, FfiOperationOutcome, FfiOperationValue},
    operations::FfiOperations,
};

/// One explicit backend user/role pair in an ordered batch.
#[derive(Clone, uniffi::Record)]
pub struct FfiRoleAssignment {
    /// Real backend user UUID; external webhook identities are not user accounts.
    pub user_id: String,
    /// Server role UUID to assign.
    pub role_id: String,
}

/// One explicit backend user's desired ban state in an ordered batch.
#[derive(Clone, uniffi::Record)]
pub struct FfiBanChange {
    /// Real backend user UUID.
    pub user_id: String,
    /// Desired server ban state, subject to backend owner protection.
    pub banned: bool,
}
fn ids(values: Vec<String>) -> Result<Vec<papo_sdk_ui::sdk::Uuid>, FfiOperationError> {
    values
        .into_iter()
        .map(|value| parse_uuid(&value).map_err(Into::into))
        .collect()
}
#[uniffi::export]
impl FfiOperations {
    /// Deletes channels in input order, preserving each acknowledgment or failure separately.
    /// # Errors
    /// Rejects malformed identities or a batch exceeding the SDK's 100-item limit before admission.
    pub async fn delete_channels_batch(
        &self,
        channel_ids: Vec<String>,
    ) -> Result<Vec<FfiOperationOutcome>, FfiOperationError> {
        Ok(self.batch(
            self.inner.delete_channels_batch(ids(channel_ids)?).await?,
            |()| FfiOperationValue::Empty,
        ))
    }
    /// Deletes emojis in input order without retrying rejected or ambiguous elements.
    /// # Errors
    /// Rejects malformed identities or a batch exceeding the SDK's 100-item limit before admission.
    pub async fn delete_emojis_batch(
        &self,
        emoji_ids: Vec<String>,
    ) -> Result<Vec<FfiOperationOutcome>, FfiOperationError> {
        Ok(self.batch(
            self.inner.delete_emojis_batch(ids(emoji_ids)?).await?,
            |()| FfiOperationValue::Empty,
        ))
    }
    /// Revokes webhooks in input order, retaining each original operation's source generation.
    /// # Errors
    /// Rejects malformed identities or a batch exceeding the SDK's 100-item limit before admission.
    pub async fn delete_webhooks_batch(
        &self,
        webhook_ids: Vec<String>,
    ) -> Result<Vec<FfiOperationOutcome>, FfiOperationError> {
        Ok(self.batch(
            self.inner.delete_webhooks_batch(ids(webhook_ids)?).await?,
            |()| FfiOperationValue::Empty,
        ))
    }
    /// Assigns roles in input order; each element retains backend rejection or uncertain outcome.
    /// # Errors
    /// Rejects malformed identities or a batch exceeding the SDK's 100-item limit before admission.
    pub async fn assign_roles_batch(
        &self,
        assignments: Vec<FfiRoleAssignment>,
    ) -> Result<Vec<FfiOperationOutcome>, FfiOperationError> {
        let assignments = assignments
            .into_iter()
            .map(|value| Ok((parse_uuid(&value.user_id)?, parse_uuid(&value.role_id)?)))
            .collect::<Result<Vec<_>, FfiOperationError>>()?;
        Ok(
            self.batch(self.inner.assign_roles_batch(assignments).await?, |value| {
                FfiOperationValue::UserRole {
                    value: value.into(),
                }
            }),
        )
    }
    /// Applies explicit ban changes in input order with one result per supplied element.
    /// # Errors
    /// Rejects malformed identities or a batch exceeding the SDK's 100-item limit before admission.
    pub async fn set_banned_batch(
        &self,
        changes: Vec<FfiBanChange>,
    ) -> Result<Vec<FfiOperationOutcome>, FfiOperationError> {
        let changes = changes
            .into_iter()
            .map(|value| Ok((parse_uuid(&value.user_id)?, value.banned)))
            .collect::<Result<Vec<_>, FfiOperationError>>()?;
        Ok(
            self.batch(self.inner.set_banned_batch(changes).await?, |value| {
                FfiOperationValue::Generic {
                    value: value.into(),
                }
            }),
        )
    }
}
