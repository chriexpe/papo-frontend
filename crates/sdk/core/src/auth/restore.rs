//! Startup session restoration after removal recovery; identity verification precedes Ready or gateway use.
//!
//! A stored cookie whose token has expired, or that a rotation may have replaced before
//! the last run stopped, is renewed before anything else presents it: restoring needs no
//! password while the server still renews the session.

use crate::{
    AuthState, ClientError, ClientHandle, SavedAccount, ServerAddress, secret::SecretKey,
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
        AuthState::Restoring,
        client.inner.config.call,
        Arc::clone(&client.inner.call_lease),
    );
    // Read the durable rotation marker locally. The job holds admission closed until it
    // has imported this credential; even an immediate account-auth request observes it.
    let pending = client.inner.registry.rotation_pending(account.id).await?;
    let mut jar = Arc::clone(&inner.credentials.jar).lock_owned().await;
    let task = inner.tasks.token();
    client.inner.pool.insert(Arc::clone(&inner)).await;
    let owner = client.clone();
    client.inner.runtime.spawn(async move {
        let _task = task;
        let secret = tokio::select! {
            biased;
            () = inner.driver_cancel.cancelled() => return,
            result = inner.credentials.read_secret(&owner.inner.secrets, &inner.root) => result,
        };
        let transport = secret.map_err(ClientError::from).and_then(|secret| {
            secret
                .map(|secret| owner.inner.transport(&inner.address, Some(secret.expose())))
                .transpose()
        });
        match transport {
            Ok(Some(rest)) => {
                inner
                    .credentials
                    .renewal
                    .restored(rest.session_expiry(), pending);
                *jar = Some(super::credentials::Jar {
                    verified_at: None,
                    rest,
                });
            }
            Ok(None) => {
                inner.auth.send_replace(AuthState::SignedOut);
                return;
            }
            Err(error) => {
                let state =
                    inner.admitted_auth_state(super::AuthService::failure_state(&error, true));
                inner.auth.send_replace(state);
                if state != AuthState::NeedsServer {
                    return;
                }
                // Both the host read and HTTP client construction can fail transiently.
                // Retry through the normal driver, rotating an unknown token before use.
                inner.credentials.renewal.restored(None, pending);
            }
        }
        drop(jar);
        crate::connection_driver::start(owner, inner);
    });
    Ok(())
}
