//! SDK-owned server discovery and classification; public icon bytes remain bounded by the SDK.

use crate::{client::FfiClient, error::FfiError};
use papo_sdk_ui::sdk;

/// Encoded public icon admitted under the SDK's discovery-size limit; decoding stays native.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerIcon {
    /// Trimmed format declared by the server, or none for an absent/blank declaration.
    pub format: Option<String>,
    /// Encoded image bytes, bounded by the SDK before crossing the foreign boundary.
    pub bytes: Vec<u8>,
}

/// In-memory public self-description read before an account exists.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerDiscovery {
    /// Optional server-provided display name, without an invented fallback.
    pub name: Option<String>,
    /// Whether the server advertises registration/sign-in without its shared server password.
    pub public: bool,
    /// Optional encoded icon; malformed or oversized icons are omitted by the SDK.
    pub icon: Option<FfiServerIcon>,
}

impl From<sdk::ServerDiscovery> for FfiServerDiscovery {
    fn from(value: sdk::ServerDiscovery) -> Self {
        Self {
            name: value.name,
            public: value.public,
            icon: value.icon.map(|icon| FfiServerIcon {
                format: icon.format,
                bytes: icon.bytes,
            }),
        }
    }
}

/// Saved server identity together with the public description observed while adding it.
#[derive(Clone, uniffi::Record)]
pub struct FfiAddedServer {
    /// Stable SDK registry identity of the saved server.
    pub id: String,
    /// In-memory discovery result; it is not itself a durable registry payload.
    pub discovery: FfiServerDiscovery,
}

/// Shared discovery classification for host wording; the underlying typed cause is retained.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiDiscoveryFailure {
    /// A Papo server replied that its setup has not completed.
    NotSetUp,
    /// The reply did not satisfy Papo's discovery protocol.
    NotPapo,
    /// No usable reply arrived, or a recognized server/rate-limit failure prevented discovery.
    Unreachable,
    /// A future classification that this binding cannot name more precisely.
    Unsupported,
}

/// Discovery or registry failure with both shared presentation classification and exact cause.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
#[error("discovery failed")]
pub enum FfiDiscoveryError {
    /// The probe or surrounding registry operation did not complete successfully.
    Failed {
        /// Absent when failure preceded the probe or arose while saving its result.
        classification: Option<FfiDiscoveryFailure>,
        /// Sanitized SDK validation, request, lifecycle or persistence cause.
        reason: FfiError,
    },
}

impl From<sdk::ClientError> for FfiDiscoveryError {
    fn from(value: sdk::ClientError) -> Self {
        let classification = sdk::DiscoveryFailure::classify(&value).map(|failure| match failure {
            sdk::DiscoveryFailure::NotSetUp => FfiDiscoveryFailure::NotSetUp,
            sdk::DiscoveryFailure::NotPapo => FfiDiscoveryFailure::NotPapo,
            sdk::DiscoveryFailure::Unreachable => FfiDiscoveryFailure::Unreachable,
            _ => FfiDiscoveryFailure::Unsupported,
        });
        Self::Failed {
            classification,
            reason: value.into(),
        }
    }
}

#[uniffi::export]
impl FfiClient {
    /// Validates and probes an address without saving a server or opening an account.
    ///
    /// # Errors
    /// Preserves invalid-address, closed-client and request failures with shared classification.
    pub async fn discover(&self, address: String) -> Result<FfiServerDiscovery, FfiDiscoveryError> {
        Ok(self.handle.discover(&address).await?.into())
    }
    /// Probes then durably saves a server address using the caller's Unix-microsecond timestamp.
    ///
    /// # Errors
    /// Preserves validation, duplicate-server, probe, lifecycle and durable-storage failures.
    pub async fn add_server(
        &self,
        address: String,
        added_at_us: i64,
    ) -> Result<FfiAddedServer, FfiDiscoveryError> {
        let result = self
            .handle
            .add_server(&address, sdk::UnixMicros(added_at_us))
            .await?;
        Ok(FfiAddedServer {
            id: result.id.to_string(),
            discovery: result.discovery.into(),
        })
    }
}
