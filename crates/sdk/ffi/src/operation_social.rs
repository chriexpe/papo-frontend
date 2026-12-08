//! Typed account operations; the shared SDK owns dispatch, authorization and refresh semantics.

use crate::{
    identity::parse_uuid,
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operations::FfiOperations,
};

#[uniffi::export]
impl FfiOperations {
    /// Reads the authenticated account's visible DM list, without granting access to its history.
    /// # Errors
    /// Returns backend rejection or a stale/revoked account generation.
    pub async fn direct_conversations(&self) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.read(self.inner.direct_conversations().await?, |value| {
                FfiOperationValue::Directs {
                    value: value.into(),
                }
            }),
        )
    }
    /// Verifies one conversation through the backend, including both directions of blocking.
    /// # Errors
    /// Returns backend rejection or a stale/revoked account generation.
    pub async fn direct_conversation(
        &self,
        conversation_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.read(
            self.inner
                .direct_conversation(parse_uuid(&conversation_id)?)
                .await?,
            |value| FfiOperationValue::Direct {
                value: value.into(),
            },
        ))
    }
    /// Opens or unhides a conversation with a real backend user ID.
    /// External webhook authors have no person ID and must not use a bridge account here.
    /// A DM result grants neither timeline coverage nor a read acknowledgement.
    /// # Errors
    /// Returns backend rejection (including reverse blocking), stale generation, or uncertainty.
    pub async fn open_direct_conversation(
        &self,
        user_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .open_direct_conversation(parse_uuid(&user_id)?)
                .await?,
            |value| FfiOperationValue::Direct {
                value: value.into(),
            },
        ))
    }
    /// Hides a conversation without deleting canonical history or read state.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain dispatch.
    pub async fn close_direct_conversation(
        &self,
        conversation_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .close_direct_conversation(parse_uuid(&conversation_id)?)
                .await?,
            |()| FfiOperationValue::Empty,
        ))
    }
    /// Reads only this user's outbound blocks; absence does not prove reverse-block absence.
    /// # Errors
    /// Returns backend rejection or a stale/revoked account generation.
    pub async fn blocked_users(&self) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.read(self.inner.blocked_users().await?, |value| {
            FfiOperationValue::Blocks {
                value: value.into(),
            }
        }))
    }
    /// Blocks a real backend user. The server rejects self-blocking and unknown identities.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain dispatch.
    pub async fn block_user(
        &self,
        user_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.block_user(parse_uuid(&user_id)?).await?, |()| {
                FfiOperationValue::Empty
            }),
        )
    }
    /// Removes an outbound block without reopening the conversation.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain dispatch.
    pub async fn unblock_user(
        &self,
        user_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner.unblock_user(parse_uuid(&user_id)?).await?,
            |()| FfiOperationValue::Empty,
        ))
    }
}

/// Shared SDK direct-conversation access evidence; reverse-block reasons are not guessed.
#[derive(Clone, uniffi::Enum)]
pub enum FfiDirectAccess {
    /// The conversation is currently open to this account's messages.
    Open,
    /// This account's own block prevents messaging.
    YouBlocked,
    /// The backend refuses access without disclosing whether another participant blocked it.
    Refused,
    /// The account is not a participant or the conversation no longer exists.
    Gone,
    /// The SDK supplied an access state this binding does not yet represent.
    Unsupported,
}
impl From<papo_sdk_ui::sdk::operations::social::DirectAccess> for FfiDirectAccess {
    fn from(value: papo_sdk_ui::sdk::operations::social::DirectAccess) -> Self {
        use papo_sdk_ui::sdk::operations::social::DirectAccess as D;
        match value {
            D::Open => Self::Open,
            D::YouBlocked => Self::YouBlocked,
            D::Refused => Self::Refused,
            D::Gone => Self::Gone,
            _ => Self::Unsupported,
        }
    }
}
#[uniffi::export]
impl FfiOperations {
    /// Whether `conversation` with `peer` is open to messages. Answers from the account's own
    /// block list and DM list when they settle it; only a conversation the list no longer
    /// holds (the backend leaves out hidden ones and ones blocked in either direction) asks
    /// the backend, which tells a refusal from a hidden conversation.
    /// # Errors
    /// Returns backend rejection other than a refusal or absence, or a stale/revoked account
    /// generation.
    pub async fn direct_access(
        &self,
        conversation_id: String,
        peer_id: String,
    ) -> Result<FfiDirectAccess, FfiOperationError> {
        Ok(self
            .inner
            .direct_access(parse_uuid(&conversation_id)?, parse_uuid(&peer_id)?)
            .await?
            .into())
    }
}
