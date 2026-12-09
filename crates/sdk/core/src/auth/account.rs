//! Authenticated account operations and explicit credential rotation; wire requests remain typed API calls.

use crate::{AuthService, ClientError, Generated};
use papo_api::wire::{
    ChangePasswordRequest, ConnectedDevicesResponse, DropConnectionRequest, DropConnectionResponse,
    GenericResponse,
};

impl AuthService {
    /// Rotates the session cookie now, whatever its deadline, as the SDK does by itself
    /// ahead of it. The new cookie is stored and the identity behind it verified before this
    /// returns. The connection is kept: its socket, call and requests go on with the new
    /// cookie, and generation-stamped results stay current.
    /// # Errors
    /// Returns signed-out, closed, backend or identity failures. A refusal (401, 403) leaves
    /// the account `Expired`; any other failure keeps the stored cookie for a later renewal.
    pub async fn refresh(&self) -> Result<(), ClientError> {
        let session = self.session.clone().ok_or(ClientError::SignedOut)?;
        let this = self.clone();
        self.client
            .dispatch(async move {
                this.validate(None)?;
                let _serial = this.serial.lock().await;
                let _account_serial = session.inner.auth_serial.lock().await;
                // Outside `run`'s generation fence: a renewal outlives generations, and
                // ending the current one is part of what a denied renewal does. Renewal
                // publishes its own verdict; a transient failure changes no state.
                super::renewal::renew(&session, super::renewal::Trigger::Explicit).await
            })
            .await
    }
    /// Revokes normal access immediately and performs recoverable push cleanup before erasing
    /// the credential. Pending/Unknown cleanup never leaves an ordinary signed-in session alive.
    /// Saved-account/cache semantics remain distinct from permanent removal.
    /// # Errors
    /// Returns `RemovalPending` with its durable job identity when remote cleanup cannot be
    /// established, or a typed local/remote logout failure. The registry exposes recovery state.
    pub async fn logout(&self) -> Result<(), ClientError> {
        self.validate(None)?;
        let session = self.session.clone().ok_or(ClientError::SignedOut)?;
        self.client.sign_out(session).await
    }

    /// Lists connected devices with the generation that requested them.
    /// # Errors
    /// Returns signed-out, revoked, stale or typed REST failures.
    pub async fn connected_devices(
        &self,
    ) -> Result<Generated<ConnectedDevicesResponse>, ClientError> {
        self.run(|this, epoch| async move {
            let epoch = epoch.as_ref().ok_or(ClientError::SignedOut)?;
            let rest = this.transport(Some(epoch)).await?;
            let result = this.client.inner.request(rest.connected_devices()).await?;
            this.generated(epoch, result)
        })
        .await
    }
    /// Drops one or all connected devices, as explicitly specified by the caller.
    /// # Errors
    /// Returns signed-out, revoked, stale or typed REST failures.
    pub async fn drop_connection(
        &self,
        request: DropConnectionRequest,
    ) -> Result<Generated<DropConnectionResponse>, ClientError> {
        self.run(move |this, epoch| async move {
            let epoch = epoch.as_ref().ok_or(ClientError::SignedOut)?;
            let rest = this.transport(Some(epoch)).await?;
            let result = this
                .client
                .inner
                .request(rest.drop_connection(&request))
                .await?;
            this.generated(epoch, result)
        })
        .await
    }
    /// Changes this verified account's password when the backend requires a reset.
    /// # Errors
    /// Returns backend reset-policy rejection, revoked or stale-generation failures.
    pub async fn change_password(
        &self,
        request: ChangePasswordRequest,
    ) -> Result<Generated<GenericResponse>, ClientError> {
        self.run(move |this, epoch| async move {
            let epoch = epoch.as_ref().ok_or(ClientError::SignedOut)?;
            let session = this.session.as_ref().ok_or(ClientError::SignedOut)?;
            let rest = this.transport(Some(epoch)).await?;
            let result = this
                .client
                .inner
                .request(rest.change_password(session.account().user(), &request))
                .await?;
            this.generated(epoch, result)
        })
        .await
    }
}
