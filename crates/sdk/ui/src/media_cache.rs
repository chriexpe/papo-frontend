//! The existing desktop clear-cache interaction, shared by native clients. Encoded ownership,
//! account admission and protected staging remain in the SDK media and registry services.

use papo_sdk::{ClientError, ClientHandle};
use std::sync::Arc;

/// Clears cached media references for every currently signed-in account in the captured registry.
/// Unverified accounts are skipped, as in the desktop interaction. Each admitted account is
/// attempted once; false means at least one clear failed. Staged/outgoing pins remain protected.
/// This does not make the profile-wide physical media measurement a cache-only total.
///
/// # Errors
/// A client whose admission has already closed is rejected before starting the interaction.
pub async fn clear_signed_in_media_cache(client: &ClientHandle) -> Result<bool, ClientError> {
    if client.is_closed() {
        return Err(ClientError::Closed);
    }
    let registry = Arc::clone(&client.subscribe_registry().borrow());
    let mut cleared = true;
    for account in &registry.accounts {
        let Ok(session) = client.session(account.id) else {
            continue;
        };
        if session.media().clear_cache().await.is_err() {
            cleared = false;
        }
    }
    Ok(cleared)
}
