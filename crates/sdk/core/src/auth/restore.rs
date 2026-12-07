//! Startup session restoration after removal recovery; identity verification precedes Ready or gateway use.
//!
//! A stored cookie whose token has expired, or that a rotation may have replaced before
//! the last run stopped, is renewed before anything else presents it: restoring needs no
//! password while the server still renews the session.

use crate::{
    AuthState, ClientError, ClientHandle, SavedAccount, ServerAddress, Session, secret::SecretKey,
    session::SessionInner,
};
use std::sync::Arc;

pub(crate) async fn restore(
    client: &ClientHandle,
    address: ServerAddress,
    account: SavedAccount,
) -> Result<(), ClientError> {
    client
        .inner
        .secrets
        .activate(account.id, account.credential_generation)?;
    let inner = SessionInner::new_with_calls(
        account.id,
        address,
        SecretKey::new(account.id, account.credential_generation),
        Arc::clone(&client.inner.pool.next),
        client.inner.pool.root.child_token(),
        AuthState::NeedsServer,
        client.inner.config.call,
        Arc::clone(&client.inner.call_lease),
    );
    let secret_result = inner
        .credentials
        .read_secret(&client.inner.secrets, &inner.root)
        .await;
    if let Ok(Some(secret)) = &secret_result {
        let expiry = papo_api::CredentialSnapshot::import(secret.expose())
            .ok()
            .and_then(|snapshot| snapshot.session_expiry());
        let pending = client.inner.registry.rotation_pending(account.id).await?;
        inner.credentials.renewal.restored(expiry, pending);
        // This fenced read supplies both renewal's expiry and its candidate transport.
        // An imported jar is never admitted until identity verification succeeds.
        if let Ok(rest) = client
            .inner
            .transport(&inner.address, Some(secret.expose()))
        {
            *inner.credentials.jar.lock().await = Some(super::credentials::Jar {
                verified_at: None,
                rest,
            });
        }
        crate::reading::catch_up_sync::hydrate_from_storage(client, &inner).await?;
    }
    client.inner.pool.insert(Arc::clone(&inner)).await;
    let result = match secret_result {
        Ok(Some(_)) => {
            let session = Session {
                inner: Arc::clone(&inner),
                client: client.clone(),
            };
            let epoch = inner.epochs.current();
            crate::scoped_request::authenticated(&session, &epoch)
                .await
                .map(|_| true)
        }
        Ok(None) => Ok(false),
        Err(error) => Err(error.into()),
    };
    match result {
        Ok(true) => {
            inner.auth.send_replace(AuthState::Ready);
            crate::connection_driver::start(client.clone(), inner);
        }
        Ok(false) => {
            inner.auth.send_replace(AuthState::SignedOut);
        }
        Err(error) => {
            // Not a verdict on the credentials (storage, a stopped task): keep trying, as for
            // an unreachable server, rather than claim a `Ready` that never connects.
            let state = match super::AuthService::failure_state(&error, true) {
                AuthState::Ready => AuthState::NeedsServer,
                state => state,
            };
            inner.auth.send_replace(state);
            if state == AuthState::NeedsServer {
                crate::connection_driver::start(client.clone(), inner);
            }
        }
    }
    Ok(())
}
