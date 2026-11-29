//! Moving the client-wide call to another account (`ClientHandle::switch_call`).
//! The work runs on the SDK runtime, as every public async API does, and stops with its
//! caller. Lease states, drain deadlines and joining belong to `lease.rs` and the coordinator.

use crate::{AccountId, ClientHandle, Session, Uuid};
use std::sync::{Arc, Mutex, PoisonError};
use tokio_util::sync::CancellationToken;

use super::{
    handle::CallHandle,
    model::{CallEndReason, CallError, CallSettings},
};

/// A joined call the caller has not received yet.
///
/// The dispatched work puts its handle here instead of returning it, so a caller that is gone
/// can never leave a live call nobody holds: whichever of the work and the caller's drop guard
/// runs second finds the handle unclaimed and leaves it.
type UnclaimedCall = Arc<Mutex<Option<CallHandle>>>;

fn take(unclaimed: &UnclaimedCall) -> Option<CallHandle> {
    unclaimed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
}

/// Cancels the dispatched switch when the caller drops its future, and leaves a call it
/// joined that the caller never received (ending as `LocalLeave`: the caller gave it up).
struct SwitchGuard {
    cancel: CancellationToken,
    unclaimed: UnclaimedCall,
}

impl Drop for SwitchGuard {
    fn drop(&mut self) {
        // Cancel before looking: the work stores its handle before it checks for cancellation.
        self.cancel.cancel();
        if let Some(handle) = take(&self.unclaimed) {
            handle.leave();
        }
    }
}

impl ClientHandle {
    /// Transfers the client-wide call lease to `(account, channel)`, arriving with `settings`.
    ///
    /// Validates target preconditions first, leaves any active call on another account, waits
    /// for its media lease to drain within `CallConfig::drain_timeout`, and joins on the target
    /// session's socket. Switching the viewed account in UI does not call this.
    ///
    /// Runs on the SDK runtime, so any executor may poll it. Dropping the future stops the
    /// switch: it never joins afterwards, and a call it had already joined is left. A call
    /// already ended for the switch stays ended.
    ///
    /// # Errors
    /// Returns typed precondition, drain (`ReleasePending`) or lifecycle errors.
    pub async fn switch_call(
        &self,
        account: AccountId,
        channel: Uuid,
        settings: CallSettings,
    ) -> Result<CallHandle, CallError> {
        let guard = SwitchGuard {
            cancel: self.inner.pool.root.child_token(),
            unclaimed: Arc::default(),
        };
        let this = self.clone();
        let cancel = guard.cancel.clone();
        let unclaimed = Arc::clone(&guard.unclaimed);
        let outcome = self
            .dispatch(async move {
                Ok(switch(&this, account, channel, settings, &cancel, &unclaimed).await)
            })
            .await
            // The client closing and the runtime losing the task both mean no switch happened.
            .unwrap_or(Err(CallError::Closed));
        let handle = outcome.and_then(|()| take(&guard.unclaimed).ok_or(CallError::Closed));
        drop(guard);
        handle
    }
}

/// The switch itself, on the SDK runtime. On success the joined handle is in `unclaimed`.
async fn switch(
    client: &ClientHandle,
    account: AccountId,
    channel: Uuid,
    settings: CallSettings,
    cancel: &CancellationToken,
    unclaimed: &UnclaimedCall,
) -> Result<(), CallError> {
    if client.is_closed() || cancel.is_cancelled() {
        return Err(CallError::Closed);
    }
    if client.inner.config.media_engine.is_none() {
        return Err(CallError::MediaUnavailable);
    }
    if client.inner.call_lease.is_release_pending() {
        return Err(CallError::ReleasePending);
    }
    // Verify the target before tearing down an existing call.
    let target = validate_target(client, account, channel)?;
    // A caller gone by now must not cost the current call: check before ending it.
    if cancel.is_cancelled() {
        return Err(CallError::Closed);
    }

    if let Some(current) = client.inner.call_lease.active()
        && current.account != account
        && let Ok(old_session) = client.session(current.account)
    {
        let draining = old_session
            .inner
            .calls
            .end_active(CallEndReason::Switched, Some(&client.inner.runtime));
        if let Some(prev_attempt) = draining {
            // A dropped caller stops the wait; the teardown's own watchdog still bounds the
            // drain and records `ReleasePending` if the driver is stuck.
            let waited = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(CallError::Closed),
                waited = tokio::time::timeout(
                    client.inner.config.call.drain_timeout,
                    client.inner.call_lease.wait_drained(prev_attempt),
                ) => waited,
            };
            match waited {
                Ok(Ok(())) => {}
                Ok(Err(error)) => return Err(error),
                Err(_) => {
                    client.inner.call_lease.mark_release_pending(prev_attempt);
                    return Err(CallError::ReleasePending);
                }
            }
        }
    }

    if cancel.is_cancelled() {
        return Err(CallError::Closed);
    }
    let handle = target.calls().join(channel, settings)?;
    *unclaimed.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
    // Store, then check: a caller dropped on another thread during the synchronous join may
    // have run its guard before the store, finding nothing to leave.
    if cancel.is_cancelled()
        && let Some(handle) = take(unclaimed)
    {
        handle.leave();
        return Err(CallError::Closed);
    }
    Ok(())
}

/// The target session, if it is online and admits `connect_voice` on `channel`.
fn validate_target(
    client: &ClientHandle,
    account: AccountId,
    channel: Uuid,
) -> Result<Session, CallError> {
    let target = client.session(account).map_err(|error| match error {
        crate::ClientError::Closed => CallError::Closed,
        _ => CallError::AccountNotFound,
    })?;
    let status = *target.subscribe_connection().borrow();
    if status.state != crate::ConnectionState::Online || status.generation != target.generation() {
        return Err(CallError::Offline);
    }
    let resources = target.subscribe_resources().borrow().clone();
    if resources.generation != status.generation {
        return Err(CallError::PermissionUnknown);
    }
    match crate::permissions::voice_access(&resources, account.user(), channel) {
        crate::permissions::VoiceAccess::Allowed => Ok(target),
        crate::permissions::VoiceAccess::NotVoiceChannel => Err(CallError::NotVoiceChannel),
        crate::permissions::VoiceAccess::Denied => Err(CallError::Forbidden),
        crate::permissions::VoiceAccess::Unknown => Err(CallError::PermissionUnknown),
    }
}
