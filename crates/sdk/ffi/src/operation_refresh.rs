//! Refresh-only recovery delegates to the SDK without repeating an acknowledged mutation.

use std::sync::Arc;

use papo_sdk_ui::sdk;

use crate::{
    identity::parse_uuid,
    operation_result::{FfiOperationContext, FfiOperationError, FfiRefreshStatus},
    operations::FfiOperations,
};

/// The bounded metadata domain requested by an explicit refresh action.
#[derive(Clone, uniffi::Enum)]
pub enum FfiMetadataScope {
    /// Current server facts, excluding inline icon bytes.
    Server,
    /// Backend channels and their permission overrides.
    Channels,
    /// Role definitions and labels of already-retained people.
    Roles,
    /// This account's direct-conversation visibility and outbound blocks.
    Social,
    /// Backend notification preferences, preserving independent device overrides.
    AccountSettings,
    /// One explicitly requested profile and its lightweight member summary.
    Profile {
        /// Backend user UUID.
        user_id: String,
    },
    /// One lightweight member summary, without requesting profile or avatar bytes.
    Member {
        /// Backend user UUID.
        user_id: String,
    },
    /// Canonical channel pins, without timeline coverage or a read acknowledgment.
    Pins {
        /// Backend channel UUID.
        channel_id: String,
    },
}

impl TryFrom<FfiMetadataScope> for sdk::operations::MetadataScope {
    type Error = FfiOperationError;

    fn try_from(value: FfiMetadataScope) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiMetadataScope::Server => Self::Server,
            FfiMetadataScope::Channels => Self::Channels,
            FfiMetadataScope::Roles => Self::Roles,
            FfiMetadataScope::Social => Self::Social,
            FfiMetadataScope::AccountSettings => Self::AccountSettings,
            FfiMetadataScope::Profile { user_id } => Self::Profile(parse_uuid(&user_id)?),
            FfiMetadataScope::Member { user_id } => Self::Member(parse_uuid(&user_id)?),
            FfiMetadataScope::Pins { channel_id } => Self::Pins(parse_uuid(&channel_id)?),
        })
    }
}

/// The outcome of a metadata read/publication, independent of any prior server acknowledgment.
#[derive(Clone, uniffi::Record)]
pub struct FfiMetadataRefreshResult {
    /// Original session and connection generation to validate before presentation.
    pub context: Arc<FfiOperationContext>,
    /// Updated or a typed refresh warning; neither authorizes replaying a mutation.
    pub status: FfiRefreshStatus,
}

#[uniffi::export]
impl FfiOperations {
    /// Retries only a selected metadata read after a refresh warning.
    ///
    /// This never dispatches a mutation and does not reconcile or retry an unknown outcome.
    /// # Errors
    /// Returns invalid identity, account revocation, authentication or replaced-generation
    /// failures. Fetch, cache and concurrent-publication faults remain typed status warnings.
    pub async fn refresh_metadata(
        &self,
        scope: FfiMetadataScope,
    ) -> Result<FfiMetadataRefreshResult, FfiOperationError> {
        let result = self.inner.refresh_metadata(scope.try_into()?).await?;
        Ok(FfiMetadataRefreshResult {
            context: Arc::new(FfiOperationContext {
                receipt: sdk::OperationReceipt {
                    account: self.session.account(),
                    generation: result.generation,
                    value: (),
                    refresh: sdk::RefreshStatus::NotRequired,
                },
                session: self.session.clone(),
            }),
            status: result.value.into(),
        })
    }
}
