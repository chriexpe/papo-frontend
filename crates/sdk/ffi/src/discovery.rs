//! SDK-owned server discovery and classification; public icon bytes remain bounded by the SDK.

use crate::{client::FfiClient, error::FfiError};
use papo_sdk_ui::sdk;

#[derive(Clone, uniffi::Record)]
pub struct FfiServerIcon {
    pub format: Option<String>,
    pub bytes: Vec<u8>,
}

#[derive(Clone, uniffi::Record)]
pub struct FfiServerDiscovery {
    pub name: Option<String>,
    pub public: bool,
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

#[derive(Clone, uniffi::Record)]
pub struct FfiAddedServer {
    pub id: String,
    pub discovery: FfiServerDiscovery,
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiDiscoveryFailure {
    NotSetUp,
    NotPapo,
    Unreachable,
    Unsupported,
}

#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
#[error("discovery failed")]
pub enum FfiDiscoveryError {
    Failed {
        classification: Option<FfiDiscoveryFailure>,
        cause: FfiError,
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
            cause: value.into(),
        }
    }
}

#[uniffi::export]
impl FfiClient {
    pub async fn discover(&self, address: String) -> Result<FfiServerDiscovery, FfiDiscoveryError> {
        Ok(self.handle.discover(&address).await?.into())
    }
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
