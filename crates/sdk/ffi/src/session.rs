//! An exact SDK session incarnation; old foreign handles never look up or retarget a replacement.

use crate::{auth::FfiAuth, error::FfiError, identity::FfiAccountId};
use papo_sdk_ui::sdk;
use std::sync::Arc;

#[derive(uniffi::Object)]
pub struct FfiSession {
    pub(crate) inner: sdk::Session,
}

impl FfiSession {
    pub(crate) fn from_sdk(inner: sdk::Session) -> Arc<Self> {
        Arc::new(Self { inner })
    }

    pub(crate) fn ensure_open(&self) -> Result<(), FfiError> {
        if self.inner.is_closed() {
            Err(FfiError::Closed)
        } else {
            Ok(())
        }
    }

    /// Native host integration gets this exact revocable capability, never a new lookup.
    #[must_use]
    pub fn native_session(&self) -> sdk::Session {
        self.inner.clone()
    }
}

#[uniffi::export]
impl FfiSession {
    pub fn account(&self) -> FfiAccountId {
        self.inner.account().into()
    }
    pub fn is_closed(&self) -> bool {
        self.inner.is_closed()
    }
    pub fn generation(&self) -> u64 {
        self.inner.generation().get()
    }
    pub fn auth(&self) -> Arc<FfiAuth> {
        FfiAuth::from_sdk(self.inner.auth())
    }
    pub async fn make_active(&self) -> Result<(), FfiError> {
        Ok(self.inner.make_active().await?)
    }
    pub fn reconnect(&self) -> Result<(), FfiError> {
        Ok(self.inner.reconnect()?)
    }
}
