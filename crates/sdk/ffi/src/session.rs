//! An exact SDK session incarnation; old foreign handles never look up or retarget a replacement.

use crate::{auth::FfiAuth, error::FfiError, identity::FfiAccountId};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Revocable capability for one verified account incarnation and its original SDK services.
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
    /// Retains this exact revocable incarnation in an independently owned foreign wrapper.
    /// No account registry lookup, connection or replacement-session admission occurs.
    ///
    /// # Errors
    /// Returns `Closed` when this original incarnation was already revoked.
    pub fn retain(&self) -> Result<Arc<Self>, FfiError> {
        self.ensure_open()?;
        Ok(Self::from_sdk(self.inner.clone()))
    }

    /// Exact server-and-user identity retained by this handle, including after revocation.
    #[must_use]
    pub fn account(&self) -> FfiAccountId {
        self.inner.account().into()
    }
    /// Whether admission has been revoked for this incarnation.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.inner.is_closed()
    }
    /// Current request/socket generation of this original session incarnation.
    /// Reconnect may advance it; this handle never follows a replacement session.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.inner.generation().get()
    }
    /// Authentication operations bound to this original account incarnation.
    #[must_use]
    pub fn auth(&self) -> Arc<FfiAuth> {
        FfiAuth::from_sdk(self.inner.auth())
    }
    /// Persists this account as its server's active account through the SDK registry.
    /// # Errors
    /// Preserves closed/replaced-session and durable registry failures.
    pub async fn make_active(&self) -> Result<(), FfiError> {
        Ok(self.inner.make_active().await?)
    }
    /// Requests reconnect for this incarnation without creating a foreign retry worker.
    /// # Errors
    /// Returns the SDK's lifecycle failure if the original session can no longer reconnect.
    pub fn reconnect(&self) -> Result<(), FfiError> {
        Ok(self.inner.reconnect()?)
    }
}

#[cfg(test)]
mod tests {
    //! Native ownership transfer retains the original revocation boundary.

    use super::*;
    use crate::test_support::{Harness, TestResult};

    #[test]
    fn retained_wrapper_outlives_its_donor_but_never_follows_a_new_login() -> TestResult {
        let harness = Harness::open(sdk::ClientConfig::default())?;
        let original = harness.login("retain-owner")?;
        let retained = original.retain()?;
        assert_eq!(retained.account(), original.account());
        drop(original);
        assert!(!retained.is_closed());
        harness.run(async {
            retained.auth().logout().await?;
            let replacement = harness
                .client
                .auth(&harness.server_id.to_string())?
                .login("retain-owner".into(), "Aabcdefghijklmnop!".into(), 0)
                .await?;
            assert_eq!(retained.account(), replacement.account());
            assert!(retained.is_closed());
            assert!(!replacement.is_closed());
            assert!(matches!(retained.retain(), Err(FfiError::Closed)));
            Ok::<_, Box<dyn std::error::Error>>(())
        })??;
        Ok(())
    }
}
