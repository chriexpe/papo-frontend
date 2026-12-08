//! Lossless foreign identities; canonicalization and authentication remain SDK responsibilities.

use crate::error::FfiError;
use papo_sdk_ui::sdk;

/// Account identity includes the canonical server digest and the backend user UUID.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiAccountId {
    /// Frozen v1 canonical server digest, encoded as 32 lowercase hexadecimal characters.
    pub server_id: String,
    /// Backend user UUID within that exact server identity.
    pub user_id: String,
}

impl From<sdk::AccountId> for FfiAccountId {
    fn from(value: sdk::AccountId) -> Self {
        Self {
            server_id: value.server().to_string(),
            user_id: value.user().to_string(),
        }
    }
}

impl TryFrom<&FfiAccountId> for sdk::AccountId {
    type Error = FfiError;
    fn try_from(value: &FfiAccountId) -> Result<Self, Self::Error> {
        Ok(Self::new(
            parse_server(&value.server_id)?,
            parse_uuid(&value.user_id)?,
        ))
    }
}

impl TryFrom<FfiAccountId> for sdk::AccountId {
    type Error = FfiError;
    fn try_from(value: FfiAccountId) -> Result<Self, Self::Error> {
        Self::try_from(&value)
    }
}

pub(crate) fn parse_uuid(value: &str) -> Result<sdk::Uuid, FfiError> {
    sdk::Uuid::parse_str(value).map_err(|_| FfiError::InvalidInput)
}

pub(crate) fn parse_server(value: &str) -> Result<sdk::ServerId, FfiError> {
    sdk::ServerId::parse(value).map_err(|_| FfiError::InvalidInput)
}

/// The canonical address and its frozen v1 identity, produced by the SDK parser.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerAddress {
    /// SDK-normalized server base address; this is sensitive connection metadata.
    pub canonical: String,
    /// Frozen v1 identity digest corresponding to this canonical address.
    pub id: String,
}

/// Validates a server address without making a request.
/// # Errors
/// Returns `InvalidInput` when the SDK's frozen canonicalization rules reject the address.
#[uniffi::export]
pub fn canonical_server_address(address: &str) -> Result<FfiServerAddress, FfiError> {
    let parsed = sdk::ServerAddress::parse(address).map_err(|_| FfiError::InvalidInput)?;
    Ok(FfiServerAddress {
        canonical: parsed.as_str().to_owned(),
        id: parsed.id().to_string(),
    })
}
