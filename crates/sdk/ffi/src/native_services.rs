//! Opaque native service injection from the single final host image; no platform dependency.

use std::sync::Arc;

use crate::{
    client::FfiClient, client_config::FfiClientConfig, error::FfiError, secret::FfiSecretStore,
};

/// Native SDK ports prepared by the final linked host image.
///
/// Foreign code can pass this capability to construction, but cannot manufacture engine,
/// recorder, exporter or screen-source identities. This object contains no SDK runtime.
#[derive(uniffi::Object)]
pub struct FfiNativeServices {
    config: papo_sdk_ui::sdk::ClientConfig,
}

impl FfiNativeServices {
    /// Wraps native SDK ports from the image containing this exact `UniFFI` component.
    /// Runtime, profile, credential and account ownership begin only when the client opens.
    #[must_use]
    pub fn from_sdk(config: papo_sdk_ui::sdk::ClientConfig) -> Arc<Self> {
        Arc::new(Self { config })
    }
}

#[uniffi::export]
impl FfiClient {
    /// Opens with host-native ports supplied by the same final shared library.
    /// # Errors
    /// Preserves profile ownership, configuration, credential and SDK startup failures.
    #[uniffi::constructor]
    pub fn open_with_native(
        config: FfiClientConfig,
        store: Arc<dyn FfiSecretStore>,
        services: &Arc<FfiNativeServices>,
    ) -> Result<Arc<Self>, FfiError> {
        Self::open_native(config, store, services.config.clone())
    }
}
