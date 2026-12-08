//! Opaque native capabilities created in the final Android library; no global pointer registry.
//!
//! Native factory, surfaces and screen sources must be linked with this crate in one final
//! library. An SDK instance in a separate dynamic library does not share Rust static identity.
//! Destination bytes remain native; Kotlin receives ownership handles only.

use crate::error::FfiError;
use papo_sdk_ui::sdk;
use std::sync::{Arc, Mutex};

/// A host video destination created by JNI or another native host in the same library.
#[derive(uniffi::Object)]
pub struct FfiVideoDestination {
    inner: Arc<dyn sdk::VideoDestination>,
    owner: Option<(sdk::AccountId, sdk::CallAttemptId)>,
    released: Option<tokio::sync::watch::Receiver<bool>>,
}

impl FfiVideoDestination {
    /// Wraps a real native destination without exposing raw pointers or pixel payloads.
    #[must_use]
    pub fn from_native(inner: Arc<dyn sdk::VideoDestination>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            owner: None,
            released: None,
        })
    }

    /// A platform Surface bound to an exact call. The native writer publishes `true` only
    /// after releasing its operating-system window; a revoke or failed writer is not drain.
    #[must_use]
    pub fn for_call(
        inner: Arc<dyn sdk::VideoDestination>,
        call: &sdk::CallHandle,
        released: tokio::sync::watch::Receiver<bool>,
    ) -> Arc<Self> {
        Arc::new(Self {
            inner,
            owner: Some((call.account(), call.attempt())),
            released: Some(released),
        })
    }

    pub(crate) fn destination_for(
        &self,
        call: &sdk::CallHandle,
    ) -> Result<Arc<dyn sdk::VideoDestination>, crate::call_errors::FfiCallError> {
        if self
            .owner
            .is_some_and(|owner| owner != (call.account(), call.attempt()))
        {
            return Err(crate::call_errors::FfiCallError::Ended);
        }
        Ok(Arc::clone(&self.inner))
    }
}

#[uniffi::export]
impl FfiVideoDestination {
    /// Opaque identity for correlating the bound native surface, never a memory address.
    pub fn id(&self) -> u64 {
        self.inner.id().raw()
    }

    /// Revokes this destination permanently; a replacement surface needs a new capability.
    pub fn release(&self) {
        self.inner.revoke();
    }

    /// Waits for the platform's actual window release. Hosts without a drain observer return
    /// Unavailable; request/timeout/failure never masquerades as native completion.
    pub async fn wait_released(&self) -> Result<(), FfiError> {
        let mut released = self.released.clone().ok_or(FfiError::Unavailable)?;
        loop {
            if *released.borrow_and_update() {
                return Ok(());
            }
            released
                .changed()
                .await
                .map_err(|_| FfiError::Unavailable)?;
        }
    }
}

impl Drop for FfiVideoDestination {
    fn drop(&mut self) {
        self.inner.revoke();
    }
}

/// A chosen platform screen source that can be transferred into one call exactly once.
#[derive(uniffi::Object)]
pub struct FfiScreenSource {
    inner: Mutex<Option<Arc<dyn sdk::ScreenSource>>>,
}

impl FfiScreenSource {
    /// Wraps the platform capture session. Its native Drop must schedule nonblocking release.
    #[must_use]
    pub fn from_native(inner: Arc<dyn sdk::ScreenSource>) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Some(inner)),
        })
    }

    pub(crate) fn take(&self) -> Result<Arc<dyn sdk::ScreenSource>, FfiError> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .ok_or(FfiError::Closed)
    }
}

#[uniffi::export]
impl FfiScreenSource {
    /// Releases a source that has not been transferred. An active share is stopped on its call.
    pub fn release(&self) {
        let source = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(source);
    }
}
