//! Typed account operations; the shared SDK owns dispatch, authorization and refresh semantics.

use crate::{
    identity::parse_uuid,
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operation_wire::{
        FfiChangeChannelPositionRequest, FfiCreateChannelRequest,
        FfiUpdateChannelPermissionsRequest, FfiUpdateChannelRequest,
    },
    operations::FfiOperations,
};

#[uniffi::export]
impl FfiOperations {
    /// Creates a text, voice or category channel using the pinned backend's creation contract.
    /// Parent and access-role fields are submitted unchanged; the backend validates them atomically.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn create_channel(
        &self,
        request: FfiCreateChannelRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.create_channel(request.into()).await?, |value| {
                FfiOperationValue::Channel {
                    value: value.into(),
                }
            }),
        )
    }
    /// Replaces channel name and optionally topic; this endpoint cannot change channel type.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn update_channel(
        &self,
        channel_id: String,
        request: FfiUpdateChannelRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .update_channel(parse_uuid(&channel_id)?, request.into())
                .await?,
            |value| FfiOperationValue::Channel {
                value: value.into(),
            },
        ))
    }
    /// Deletes a channel once, leaving rejection and confirmation presentation to the caller.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn delete_channel(
        &self,
        channel_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner.delete_channel(parse_uuid(&channel_id)?).await?,
            |()| FfiOperationValue::Empty,
        ))
    }
    /// Moves a channel using one-based positions. A stale old position is rejected by the backend.
    /// `parent_id` absent keeps the category; an empty string removes it.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn move_channel(
        &self,
        channel_id: String,
        request: FfiChangeChannelPositionRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .move_channel(parse_uuid(&channel_id)?, request.into())
                .await?,
            |value| FfiOperationValue::Channel {
                value: value.into(),
            },
        ))
    }
    /// Reads authoritative role overrides without treating cached permissions as authorization.
    /// # Errors
    /// Returns a typed backend, decoding or current-session error.
    pub async fn channel_permissions(
        &self,
        channel_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.read(
            self.inner
                .channel_permissions(parse_uuid(&channel_id)?)
                .await?,
            |value| FfiOperationValue::ChannelPermissions {
                value: value.into(),
            },
        ))
    }
    /// Replaces the backend's four channel permissions for one role.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn update_channel_permissions(
        &self,
        channel_id: String,
        role_id: String,
        request: FfiUpdateChannelPermissionsRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .update_channel_permissions(
                    parse_uuid(&channel_id)?,
                    parse_uuid(&role_id)?,
                    request.into(),
                )
                .await?,
            |value| FfiOperationValue::UpdatedChannelPermissions {
                value: value.into(),
            },
        ))
    }
    /// Removes a role override; the server role itself remains intact.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn remove_channel_role(
        &self,
        channel_id: String,
        role_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .remove_channel_role(parse_uuid(&channel_id)?, parse_uuid(&role_id)?)
                .await?,
            |()| FfiOperationValue::Empty,
        ))
    }
}
