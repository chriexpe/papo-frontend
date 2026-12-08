//! Foreign construction settings; platform-native media capabilities are injected in Rust at bootstrap.

use crate::error::FfiError;
use crate::secret::SecretBytes;
use papo_sdk_ui::sdk as sdk;
use std::time::Duration;

/// One SDK profile. Provider keys are input-only and must never be logged.
#[derive(Clone, uniffi::Record)]
pub struct FfiClientConfig {
    /// Absolute private profile directory; one SDK client may own it at a time.
    pub data_root: String,
    /// Global physical byte ceiling; protected durable data is never evicted to meet it.
    pub disk_budget_bytes: u64,
    /// Separate byte allowance for attachment staging and protected outgoing files.
    pub outgoing_budget_bytes: u64,
    /// Per-account number of inactive history windows retained in memory.
    pub idle_history_channels: u32,
    /// Per-account byte allowance for inactive history windows.
    pub idle_history_bytes: u64,
    /// Optional UTF-8 Giphy credential, used only by the external provider transport.
    pub giphy_api_key: Option<SecretBytes>,
    /// Nonzero deadline in milliseconds for REST requests and gateway handshakes.
    pub request_timeout_ms: u64,
    /// Nonzero deadline in milliseconds for each asynchronous platform credential call.
    pub credential_timeout_ms: u64,
}

/// Android defaults; the profile's protected outgoing allocation is independent of its cache.
#[uniffi::export]
#[must_use]
pub fn ffi_client_config(data_root: String) -> FfiClientConfig {
    FfiClientConfig {
        data_root,
        disk_budget_bytes: 256 * 1024 * 1024,
        outgoing_budget_bytes: 2 * 1024 * 1024 * 1024,
        idle_history_channels: 4,
        idle_history_bytes: 32 * 1024 * 1024,
        giphy_api_key: None,
        request_timeout_ms: 30_000,
        credential_timeout_ms: 30_000,
    }
}

impl FfiClientConfig {
    pub(crate) fn apply(&self, mut config: sdk::ClientConfig) -> Result<sdk::ClientConfig, FfiError> {
        if !std::path::Path::new(&self.data_root).is_absolute()
            || self.request_timeout_ms == 0
            || self.credential_timeout_ms == 0
        {
            return Err(FfiError::InvalidInput);
        }
        config.history.idle_channels = usize::try_from(self.idle_history_channels)
            .map_err(|_| FfiError::InvalidInput)?;
        config.history.idle_bytes = usize::try_from(self.idle_history_bytes)
            .map_err(|_| FfiError::InvalidInput)?;
        config.disk.bytes = self.disk_budget_bytes;
        config.disk.staging_bytes = self.outgoing_budget_bytes;
        config.request_timeout = Duration::from_millis(self.request_timeout_ms);
        config.credential_timeout = Duration::from_millis(self.credential_timeout_ms);
        config.giphy = self
            .giphy_api_key
            .as_ref()
            .map(|key| {
                let key = String::from_utf8(key.0.clone())
                    .map_err(|_| FfiError::InvalidInput)?;
                sdk::GiphyConfig::new(key).map_err(|_| FfiError::InvalidInput)
            })
            .transpose()?;
        Ok(config)
    }
}
