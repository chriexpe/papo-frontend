//! SDK-bounded ordered batches retain each individual acknowledgment or unknown outcome.

use crate::{identity::parse_uuid, operation_result::*, operations::FfiOperations};

#[derive(Clone, uniffi::Record)]
pub struct FfiRoleAssignment { pub user_id: String, pub role_id: String }
#[derive(Clone, uniffi::Record)]
pub struct FfiBanChange { pub user_id: String, pub banned: bool }
fn ids(values: Vec<String>) -> Result<Vec<papo_sdk_ui::sdk::Uuid>, FfiOperationError> {
    values.iter().map(|value| parse_uuid(value).map_err(Into::into)).collect()
}
#[uniffi::export]
impl FfiOperations {
    pub async fn delete_channels_batch(&self, channel_ids: Vec<String>) -> Result<Vec<FfiOperationOutcome>, FfiOperationError> {
        Ok(self.batch(self.inner.delete_channels_batch(ids(channel_ids)?).await?, |_| FfiOperationValue::Empty))
    }
    pub async fn delete_emojis_batch(&self, emoji_ids: Vec<String>) -> Result<Vec<FfiOperationOutcome>, FfiOperationError> {
        Ok(self.batch(self.inner.delete_emojis_batch(ids(emoji_ids)?).await?, |_| FfiOperationValue::Empty))
    }
    pub async fn delete_webhooks_batch(&self, webhook_ids: Vec<String>) -> Result<Vec<FfiOperationOutcome>, FfiOperationError> {
        Ok(self.batch(self.inner.delete_webhooks_batch(ids(webhook_ids)?).await?, |_| FfiOperationValue::Empty))
    }
    pub async fn assign_roles_batch(&self, assignments: Vec<FfiRoleAssignment>) -> Result<Vec<FfiOperationOutcome>, FfiOperationError> {
        let assignments = assignments.into_iter().map(|value| Ok((parse_uuid(&value.user_id)?, parse_uuid(&value.role_id)?))).collect::<Result<Vec<_>, FfiOperationError>>()?;
        Ok(self.batch(self.inner.assign_roles_batch(assignments).await?, |value| FfiOperationValue::UserRole { value: value.into() }))
    }
    pub async fn set_banned_batch(&self, changes: Vec<FfiBanChange>) -> Result<Vec<FfiOperationOutcome>, FfiOperationError> {
        let changes = changes.into_iter().map(|value| Ok((parse_uuid(&value.user_id)?, value.banned))).collect::<Result<Vec<_>, FfiOperationError>>()?;
        Ok(self.batch(self.inner.set_banned_batch(changes).await?, |value| FfiOperationValue::Generic { value: value.into() }))
    }
}
