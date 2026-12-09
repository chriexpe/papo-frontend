//! Shared credential/renewal context. A cleanup context has no Session, gateway, private-data
//! admission or publication authority; it uses the same exact key and rotation algorithm.

use super::{Credentials, credentials::Jar};
use crate::{AccountId, ClientError, ClientHandle, ServerAddress, Session, secret::SecretKey};
use tokio_util::sync::CancellationToken;

/// Borrowed view of the one account credential gate, with optional live publication authority.
pub(crate) struct CredentialOwner<'a> {
    /// Existing client runtime, transport configuration and durable state owner.
    pub client: &'a ClientHandle,
    /// Exact backend identity against which every authenticated admission is checked.
    pub account: AccountId,
    /// Original canonical server scope; its diagnostic representation is redacted.
    pub address: &'a ServerAddress,
    /// Original generation-qualified protected entry and shared renewal state.
    pub credentials: &'a Credentials,
    /// Session lifetime for live admission; client lifetime for restricted cleanup.
    pub cancel: &'a CancellationToken,
    /// The only authority for normal epoch/policy publication, absent during cleanup.
    pub session: Option<&'a Session>,
}

impl<'a> CredentialOwner<'a> {
    /// Borrows the original session without resolving through the currently selected account.
    pub fn for_session(session: &'a Session) -> Self {
        Self {
            client: &session.client,
            account: session.account(),
            address: &session.inner.address,
            credentials: &session.inner.credentials,
            cancel: &session.inner.root,
            session: Some(session),
        }
    }

    /// Normal driver retirement or client cancellation closes credential admission.
    pub fn closed(&self) -> bool {
        self.cancel.is_cancelled()
            || self
                .session
                .is_some_and(|session| session.inner.driver_cancel.is_cancelled())
    }

    /// Imports a fenced protected snapshot using the caller's original cancellation scope.
    pub async fn stored_transport(
        &self,
        cancel: &CancellationToken,
    ) -> Result<papo_api::RestClient, ClientError> {
        let secret = self
            .credentials
            .read_secret(&self.client.inner.secrets, cancel)
            .await?
            .ok_or(ClientError::SignedOut)?;
        self.client
            .inner
            .transport(self.address, Some(secret.expose()))
    }
}

/// Restricted reconstitution after normal session users have been revoked and joined.
/// It is never inserted in `SessionPool` or returned to a client consumer.
pub(crate) struct CleanupCredential {
    client: ClientHandle,
    address: ServerAddress,
    credentials: Credentials,
    cancel: CancellationToken,
}

impl CleanupCredential {
    /// Reconstitutes only the hidden job's exact key after its normal users have joined.
    pub async fn open(
        client: ClientHandle,
        address: ServerAddress,
        key: SecretKey,
    ) -> Result<Self, ClientError> {
        client
            .inner
            .secrets
            .activate(key.account(), key.generation())?;
        let cancel = client.inner.pool.root.child_token();
        let credentials = Credentials::new(key, cancel.clone());
        let this = Self {
            client,
            address,
            credentials,
            cancel,
        };
        let owner = this.owner();
        let rest = owner.stored_transport(owner.cancel).await?;
        let pending = owner
            .client
            .inner
            .registry
            .rotation_pending(owner.account)
            .await?;
        owner
            .credentials
            .renewal
            .restored(rest.session_expiry(), pending);
        *owner.credentials.jar.lock().await = Some(Jar {
            verified_at: None,
            rest,
        });
        Ok(this)
    }

    /// Presents the existing renewal/admission algorithm with no live session authority.
    pub fn owner(&self) -> CredentialOwner<'_> {
        CredentialOwner {
            client: &self.client,
            account: self.credentials.key().account(),
            address: &self.address,
            credentials: &self.credentials,
            cancel: &self.cancel,
            session: None,
        }
    }

    /// Settles an expired or possibly rotated credential through the existing renewal owner.
    /// No normal auth readiness, cache restoration or push registration is performed.
    pub async fn authenticated(&self) -> Result<papo_api::RestClient, ClientError> {
        super::admission::for_cleanup(&self.owner()).await
    }

    /// Reads the exact retained provider bytes through the same protected credential gate.
    pub async fn device(&self) -> Result<Option<crate::PushDevice>, ClientError> {
        self.credentials
            .retained_push(&self.client.inner.secrets, &self.cancel)
            .await
    }
}
