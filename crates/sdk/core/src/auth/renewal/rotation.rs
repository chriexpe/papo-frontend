//! One rotation of a session's token, under the credential gate: refresh, store the new
//! cookie, verify the identity behind it. Deciding whether to rotate belongs to `renewal`.
//!
//! What the server did is read from the jar, not from the answer: the new cookie lands in
//! the jar as the response headers arrive, before the body decodes. A rotation is recorded
//! whenever the jar's session token changed, whatever error followed.
//!
//! The gate is held across the refresh request and the secret write, unlike other locks:
//! it exists to keep every consumer off the cookie while that cookie is being replaced.
//! The identity check runs under that gate before a previously unverified jar is admitted.

use std::time::{Duration, SystemTime};

use tokio::sync::MutexGuard;

use super::{Refusal, Standing, Trigger};
use crate::{
    AuthState, ClientError, Generation, Session,
    auth::{credential_owner::CredentialOwner, deadline::Deadline},
    secret::SecretValue,
};

type Slot<'a> = MutexGuard<'a, Option<crate::auth::credentials::Jar>>;

/// Refresh can change the server cookie before its response reaches the client. Bound the
/// first wait independently of ordinary REST requests so a lost response leaves room for
/// the recovery attempt and generation turnover within the server's one-minute grace.
const FIRST_DEADLINE: Duration = Duration::from_secs(30);

/// How long the one immediate retry of a refresh with an unknown outcome may take. With the
/// first attempt's request deadline it stays inside the backend's grace minute, during which
/// the generation's clones may still present the cookie that refresh may have replaced.
const RETRY_DEADLINE: Duration = Duration::from_secs(10);

/// What a refresh that left the jar's token unchanged tells about the server's token.
enum Unchanged {
    /// The backend refused the token (401) or the user (403 `banned`): renewal is denied.
    Denied,
    /// The server answered without rotating, or the request never left: nothing changed.
    NotRotated,
    /// The server may have rotated and the answer was lost.
    Unknown,
}

pub(super) async fn rotate(session: &Session, trigger: Trigger) -> Result<(), ClientError> {
    rotate_owner(&CredentialOwner::for_session(session), trigger).await
}

/// The one rotation algorithm serves live sessions and restricted removal credentials.
pub(crate) async fn rotate_owner(
    owner: &CredentialOwner<'_>,
    trigger: Trigger,
) -> Result<(), ClientError> {
    let credentials = owner.credentials;
    let mut slot = tokio::select! {
        biased;
        () = owner.cancel.cancelled() => return Err(ClientError::Closed),
        slot = credentials.jar.lock() => slot,
    };
    // Logout stops the driver before deleting the credential and then waits for this gate:
    // a rotation not started by then never starts, so it cannot store a deleted credential.
    if owner.closed() {
        return Err(ClientError::Closed);
    }
    let clock = &owner.client.inner.config.clock;
    if !credentials.renewal.needed(trigger, clock.now()) {
        return Ok(());
    }
    let generation = owner
        .session
        .map(|session| session.inner.epochs.current().generation);
    if let Some(rotated) = credentials.renewal.unsaved() {
        save(owner, &rotated).await?;
        credentials.renewal.set_standing(Standing::Settled);
        return verify(owner, &mut slot, generation, &rotated).await;
    }
    let shared = slot
        .as_ref()
        .is_some_and(|jar| generation.is_some() && jar.verified_at == generation);
    let rest = match slot.as_ref() {
        Some(jar) if shared || jar.verified_at.is_none() => jar.rest.clone(),
        _ => owner.stored_transport(owner.cancel).await?,
    };
    owner
        .client
        .inner
        .registry
        .set_rotation_pending(owner.account, true)
        .await?;
    let mut retried = false;
    let answer = loop {
        let before = rest.credential_snapshot()?;
        let answer = refresh(owner, &rest, retried).await?;
        let after = rest.credential_snapshot()?;
        if after.has_session() && !after.same_session(&before) {
            break answer;
        }
        // A success without a new cookie is no answer to rely on: the token may have moved.
        let error = answer
            .err()
            .unwrap_or(ClientError::Api(papo_api::Error::Decode));
        // Asked again on the same jar, refresh answers a replaced cookie with the current
        // token, which then reaches every clone: the generation survives a lost answer.
        if !retried && shared && matches!(classify(&error), Unchanged::Unknown) {
            retried = true;
            continue;
        }
        return unchanged(owner, &mut slot, shared, retried, error);
    };
    let now = clock.now();
    let expires_at = answer
        .as_ref()
        .ok()
        .and_then(|answer| answer.connection.as_ref()?.expires_at.as_deref())
        .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
        .map(SystemTime::from);
    credentials
        .renewal
        .rotated(deadline_of(&rest, expires_at, now), now);
    if let Err(error) = save(owner, &rest).await {
        // The new cookie lives in `rest` (and the slot, when shared) until a retry stores it;
        // the mark stays set, so a start before then refreshes the replaced one first.
        credentials.renewal.set_standing(Standing::Unsaved(rest));
        return Err(error);
    }
    verify(owner, &mut slot, generation, &rest).await
}

/// Sends one refresh on `rest`; a retry has a shorter deadline. Only removal or shutdown
/// abandons it (the outer `Err`).
async fn refresh(
    owner: &CredentialOwner<'_>,
    rest: &papo_api::RestClient,
    retry: bool,
) -> Result<Result<papo_api::wire::RefreshResponse, ClientError>, ClientError> {
    let request_timeout = owner.client.inner.config.request_timeout;
    let deadline = request_timeout.min(if retry {
        RETRY_DEADLINE
    } else {
        FIRST_DEADLINE
    });
    tokio::select! {
        biased;
        () = owner.cancel.cancelled() => Err(ClientError::Closed),
        answer = tokio::time::timeout(deadline, rest.refresh()) => Ok(match answer {
            Ok(answer) => answer.map_err(ClientError::Api),
            Err(_) => Err(ClientError::Timeout),
        }),
    }
}

/// Stores `rest`'s cookie, then clears the rotation mark.
async fn save(owner: &CredentialOwner<'_>, rest: &papo_api::RestClient) -> Result<(), ClientError> {
    let snapshot = rest.credential_snapshot()?;
    owner
        .credentials
        .write_secret(
            &owner.client.inner.secrets,
            SecretValue::new(snapshot.expose_bytes().to_vec()),
            owner.cancel,
        )
        .await?;
    // A mark left set costs the next start one refresh before it presents the cookie,
    // which the backend answers with this same token; nothing to undo here.
    let _ = owner
        .client
        .inner
        .registry
        .set_rotation_pending(owner.account, false)
        .await;
    Ok(())
}

/// The new token's deadline: the refresh answer's `expires_at`, else the token's claims,
/// else the backend's lifetime from now.
fn deadline_of(
    rest: &papo_api::RestClient,
    expires_at: Option<SystemTime>,
    now: SystemTime,
) -> Deadline {
    let deadline = rest
        .session_expiry()
        .map_or_else(|| Deadline::assumed(now), Deadline::from_claims);
    expires_at.map_or(deadline, |expires_at| deadline.expiring_at(expires_at))
}

/// Confirms the rotated cookie still belongs to this account before reporting success.
async fn verify(
    owner: &CredentialOwner<'_>,
    slot: &mut Slot<'_>,
    generation: Option<Generation>,
    rest: &papo_api::RestClient,
) -> Result<(), ClientError> {
    let who = tokio::select! {
        biased;
        () = owner.cancel.cancelled() => return Err(ClientError::Closed),
        who = owner.client.inner.request(rest.whoami()) => who,
    };
    let result = match who {
        Ok(who)
            if who.id.as_deref().and_then(|id| id.parse().ok()) == Some(owner.account.user()) =>
        {
            if let (Some(session), Some(generation)) = (owner.session, generation)
                && session.inner.epochs.validate(generation).is_ok()
            {
                crate::notifications::backend::remember(&session.inner, generation, who.settings)?;
                super::report_refusals(session, rest);
                **slot = Some(crate::auth::credentials::Jar {
                    verified_at: Some(generation),
                    rest: rest.clone(),
                });
            } else if owner.session.is_none() {
                **slot = Some(crate::auth::credentials::Jar {
                    verified_at: None,
                    rest: rest.clone(),
                });
            }
            Ok(())
        }
        Ok(_) => Err(ClientError::Identity),
        Err(error) => Err(error),
    };
    match &result {
        Ok(()) => {
            if let Some(session) = owner.session {
                recovered(session);
            }
        }
        Err(ClientError::Identity) => deny_owner(owner, Refusal::Identity),
        Err(error) if super::is_rejection(error) => {
            if let ClientError::Api(refusal) = error {
                deny_owner(owner, Refusal::Refresh(refusal.clone()));
            }
        }
        Err(_) => {}
    }
    result
}

/// Publishes `Ready` for an account that was waiting on the server or asked to sign in
/// again; the latter's driver is parked (or never ran), so it connects again.
fn recovered(session: &Session) {
    let mut was_expired = false;
    session.inner.auth.send_if_modified(|state| {
        was_expired = *state == AuthState::Expired;
        let recovered = was_expired || *state == AuthState::NeedsServer;
        if recovered {
            *state = session.inner.admitted_auth_state(AuthState::Ready);
        }
        recovered
    });
    if was_expired && !session.inner.driver_cancel.is_cancelled() {
        let _ = session.reconnect();
    }
}

/// Settles a refresh that left the jar's token unchanged. `retried` means an earlier
/// attempt's outcome was unknown: a retry that did not rotate cannot undo that.
fn unchanged(
    owner: &CredentialOwner<'_>,
    slot: &mut Slot<'_>,
    shared: bool,
    retried: bool,
    error: ClientError,
) -> Result<(), ClientError> {
    let credentials = owner.credentials;
    let verdict = match classify(&error) {
        Unchanged::NotRotated if retried => Unchanged::Unknown,
        verdict => verdict,
    };
    match verdict {
        Unchanged::Denied => {
            // The refusal also cleared the cookie in the jar: nothing in it is usable. The
            // rotation mark stays set: the stored cookie may be a replaced one, so the next
            // start sends it only to refresh, until signing in again replaces it.
            **slot = None;
            if let ClientError::Api(refusal) = &error {
                deny_owner(owner, Refusal::Refresh(refusal.clone()));
            }
        }
        Unchanged::NotRotated => {}
        Unchanged::Unknown => {
            credentials.renewal.set_standing(Standing::Uncertain);
            if shared {
                // This generation's consumers hold the jar with the possibly replaced cookie;
                // ending the generation stops them inside the grace minute. The next one
                // refreshes before presenting anything.
                **slot = None;
                if let Some(session) = owner.session {
                    end_generation(session);
                }
            }
        }
    }
    Err(error)
}

fn classify(error: &ClientError) -> Unchanged {
    use papo_api::{Error as Api, ProblemKind};
    match error {
        // Only the backend's own refusal is a verdict: 401 `unauthorized`, 403 `banned`.
        ClientError::Api(Api::Problem {
            status: 401,
            problem,
        }) if problem.kind() != ProblemKind::ServerAccessRequired => Unchanged::Denied,
        ClientError::Api(Api::Problem {
            status: 403,
            problem,
        }) if problem.kind() == ProblemKind::Banned => Unchanged::Denied,
        // Never sent, or answered with the backend's own problem document: its refresh
        // handler rotates in one transaction and sets the cookie only when it commits.
        ClientError::Api(Api::NotDispatched | Api::Problem { .. }) => Unchanged::NotRotated,
        // Anything else may have followed a rotation, a bare 401 or 403 included: a proxy
        // or a captive portal answers so without the backend's document.
        _ => Unchanged::Unknown,
    }
}

/// Renewal is refused: stops the generation, whose sockets and requests carry a cookie
/// the server no longer takes, and asks for signing in again.
fn deny_owner(owner: &CredentialOwner<'_>, refusal: Refusal) {
    owner
        .credentials
        .renewal
        .set_standing(Standing::Denied(refusal));
    let Some(session) = owner.session else {
        return;
    };
    // Logout or removal is ending the session; its state is theirs to publish.
    if session.inner.driver_cancel.is_cancelled() {
        return;
    }
    // Before `Expired`: reconnecting needs an account that may still connect.
    end_generation(session);
    session.inner.auth.send_replace(AuthState::Expired);
}

/// Ends the running generation, if a driver runs one: its replacement admits only a
/// cookie renewal has settled. Without a driver there is no generation in use to end.
fn end_generation(session: &Session) {
    if session
        .inner
        .driver_running
        .load(std::sync::atomic::Ordering::Acquire)
    {
        let _ = session.reconnect();
    }
}
