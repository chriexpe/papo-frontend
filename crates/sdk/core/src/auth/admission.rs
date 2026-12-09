//! Verified, cancellable account REST admission; services retain their own policy and result fences.
//!
//! Every authenticated consumer of a generation gets a clone of one cookie jar, verified
//! once, so a renewal that rotates that jar reaches them all. A cookie that cannot be
//! presented as it is (expired, possibly replaced, not yet stored) is renewed before
//! admission, and a cookie the server refuses is renewed before the refusal stands. A
//! refused request is never sent again here: its caller decides, as for any rejection.

use crate::{
    ClientError, Session,
    auth::{
        credential_owner::CredentialOwner,
        renewal::{self, Trigger},
    },
    generation::Epoch,
};

/// Admission rounds: renewals between them are bounded by this.
const ROUNDS: u32 = 3;

pub(crate) async fn authenticated(
    session: &Session,
    epoch: &Epoch,
) -> Result<papo_api::RestClient, ClientError> {
    authenticated_owner(&CredentialOwner::for_session(session), Some(epoch)).await
}

/// Uses the same identity admission and bounded refusal renewal after ordinary access is revoked.
/// The restricted owner has no session epoch or policy-publication authority.
pub(crate) async fn for_cleanup(
    owner: &CredentialOwner<'_>,
) -> Result<papo_api::RestClient, ClientError> {
    authenticated_owner(owner, None).await
}

/// The one credential admission algorithm; only a live original session can publish its policy.
async fn authenticated_owner(
    owner: &CredentialOwner<'_>,
    epoch: Option<&Epoch>,
) -> Result<papo_api::RestClient, ClientError> {
    let mut round = 1;
    loop {
        settle_owner(owner, epoch).await?;
        let credentials = owner.credentials;
        let mut slot = credentials.jar.lock().await;
        validate(owner, epoch)?;
        // The gate may have changed the token's standing while admission was waiting.
        if let Some(refusal) = credentials.renewal.refusal() {
            return Err(refusal);
        }
        // A rotation may have ended unsettled while this waited for the gate.
        if credentials
            .renewal
            .must_renew(owner.client.inner.config.clock.now())
        {
            drop(slot);
            if round == ROUNDS {
                return Err(ClientError::Api(papo_api::Error::NotDispatched));
            }
            round += 1;
            continue;
        }
        if let Some(epoch) = epoch
            && let Some(jar) = slot.as_ref()
            && jar.verified_at == Some(epoch.generation)
        {
            return Ok(jar.rest.clone());
        }
        let seen = credentials.renewal.rotations();
        let rest = match slot.as_ref() {
            Some(jar) if jar.verified_at.is_none() => jar.rest.clone(),
            _ => {
                owner
                    .stored_transport(epoch.map_or(owner.cancel, |epoch| &epoch.cancel))
                    .await?
            }
        };
        // Superseding the generation stops the identity check, as it stops the request it guards.
        let checked = tokio::select! {
            biased;
            () = owner.cancel.cancelled() => return Err(ClientError::Closed),
            () = epoch_cancelled(epoch) => return Err(ClientError::Superseded),
            checked = refresh_owner_policy(owner, epoch, &rest) => checked,
        };
        match checked {
            Ok(()) => {
                if let Some(session) = owner.session {
                    renewal::report_refusals(session, &rest);
                }
                *slot = Some(super::credentials::Jar {
                    verified_at: epoch.map(|epoch| epoch.generation),
                    rest: rest.clone(),
                });
                return Ok(rest);
            }
            Err(error) if round < ROUNDS && renewal::is_rejection(&error) => {
                drop(slot);
                round += 1;
                renew_owner(owner, epoch, Trigger::Rejected { seen }).await?;
            }
            Err(error) => return Err(error),
        }
    }
}

/// A live generation may stop waiting while its rotation continues under the original owner.
async fn settle_owner(
    owner: &CredentialOwner<'_>,
    epoch: Option<&Epoch>,
) -> Result<(), ClientError> {
    if owner
        .credentials
        .renewal
        .must_renew(owner.client.inner.config.clock.now())
    {
        renew_owner(owner, epoch, Trigger::Due).await?;
    }
    Ok(())
}

/// Waits for a renewal while this generation lasts; the renewal itself goes on regardless.
async fn wait(
    epoch: &Epoch,
    renewal: impl Future<Output = Result<(), ClientError>>,
) -> Result<(), ClientError> {
    tokio::select! {
        biased;
        () = epoch.cancel.cancelled() => Err(ClientError::Superseded),
        result = renewal => result,
    }
}

/// Cleanup already runs in a client-owned task; live rotations retain their existing detached task.
async fn renew_owner(
    owner: &CredentialOwner<'_>,
    epoch: Option<&Epoch>,
    trigger: Trigger,
) -> Result<(), ClientError> {
    match (owner.session, epoch) {
        (Some(session), Some(epoch)) => wait(epoch, renewal::renew(session, trigger)).await,
        (None, None) => renewal::rotate_owner(owner, trigger).await,
        _ => Err(ClientError::Configuration),
    }
}

/// No epoch cancellation exists for a restricted cleanup capability.
async fn epoch_cancelled(epoch: Option<&Epoch>) {
    if let Some(epoch) = epoch {
        epoch.cancel.cancelled().await;
    } else {
        std::future::pending::<()>().await;
    }
}

/// Confirms the original live epoch, or only client lifetime for a restricted cleanup.
fn validate(owner: &CredentialOwner<'_>, epoch: Option<&Epoch>) -> Result<(), ClientError> {
    if owner.closed() {
        return Err(ClientError::Closed);
    }
    match (owner.session, epoch) {
        (Some(session), Some(epoch)) => session.inner.epochs.validate(epoch.generation),
        (None, None) => Ok(()),
        _ => Err(ClientError::Configuration),
    }
}

pub(crate) async fn refresh_policy(
    session: &Session,
    epoch: &Epoch,
    rest: &papo_api::RestClient,
) -> Result<(), ClientError> {
    refresh_owner_policy(&CredentialOwner::for_session(session), Some(epoch), rest).await
}

/// Verifies exact identity; only normal session admission can publish backend policy.
async fn refresh_owner_policy(
    owner: &CredentialOwner<'_>,
    epoch: Option<&Epoch>,
    rest: &papo_api::RestClient,
) -> Result<(), ClientError> {
    let who = owner.client.inner.request(rest.whoami()).await?;
    if who.id.as_deref().and_then(|id| id.parse().ok()) != Some(owner.account.user()) {
        return Err(ClientError::Identity);
    }
    if let (Some(session), Some(epoch)) = (owner.session, epoch) {
        crate::notifications::backend::remember(&session.inner, epoch.generation, who.settings)?;
    }
    Ok(())
}
