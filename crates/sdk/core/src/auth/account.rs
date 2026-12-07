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
    /// Revokes the remote cookie, deletes the local secret, then revokes all account handles.
    /// Local sign-out is attempted even if the remote request fails; uncertainty is never hidden.
    /// # Errors
    /// Returns backend or credential failures; an uncertain deletion requires read-back on reuse.
    pub async fn logout(&self) -> Result<(), ClientError> {
        let session = self.session.clone().ok_or(ClientError::SignedOut)?;
        let this = self.clone();
        self.client
            .dispatch(async move {
                let serial = session.inner.auth_serial.lock().await;
                this.validate(None)?;
                let _ = session.inner.calls.end_active(
                    crate::CallEndReason::LoggedOut,
                    Some(&this.client.inner.runtime),
                );
                session
                    .inner
                    .notifications
                    .push_closing
                    .store(true, std::sync::atomic::Ordering::Release);
                session.inner.driver_cancel.cancel();
                let epoch = session.inner.epochs.current();
                let remote = tokio::select! {
                    biased;
                    () = session.inner.root.cancelled() => return Err(ClientError::Closed),
                    () = epoch.cancel.cancelled() => Err(ClientError::Superseded),
                    result = tokio::time::timeout(
                        this.client.inner.config.request_timeout,
                        this.revoke_remote(&session, &epoch),
                    ) => result.unwrap_or(Err(ClientError::Timeout)),
                };
                drop(serial);
                // Reauthentication can reuse the same keyring slot. Check ownership under
                // the same mutation lock that installs its replacement, after remote I/O.
                let _registry = this.client.inner.mutation.lock().await;
                if !this
                    .client
                    .inner
                    .pool
                    .get(session.account())
                    .is_some_and(|current| std::sync::Arc::ptr_eq(&current, &session.inner))
                {
                    return Err(ClientError::Closed);
                }
                let deleted = super::forget_credential(&session).await;
                this.client.inner.pool.stop_if_current(&session.inner).await;
                deleted.and(remote)
            })
            .await
    }

    async fn revoke_remote(
        &self,
        session: &crate::Session,
        epoch: &crate::generation::Epoch,
    ) -> Result<(), ClientError> {
        let push = crate::notifications::push::unregister_known(session).await;
        let rest = self.transport(Some(epoch)).await?;
        let remote = self.client.inner.request(rest.logout()).await;
        match push {
            Ok(crate::PushRegistration::Unknown) | Err(_) => Err(ClientError::Timeout),
            _ => remote,
        }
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
