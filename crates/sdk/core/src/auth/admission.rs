//! Verified, cancellable account REST admission; services retain their own policy and result fences.
//!
//! Every authenticated consumer of a generation gets a clone of one cookie jar, verified
//! once, so a renewal that rotates that jar reaches them all. A cookie that cannot be
//! presented as it is (expired, possibly replaced, not yet stored) is renewed before
//! admission, and a cookie the server refuses is renewed before the refusal stands. A
//! refused request is never sent again here: its caller decides, as for any rejection.

use crate::{
    ClientError, Session,
    auth::renewal::{self, Trigger},
    generation::Epoch,
};

/// Admission rounds: renewals between them are bounded by this.
const ROUNDS: u32 = 3;

pub(crate) async fn authenticated(
    session: &Session,
    epoch: &Epoch,
) -> Result<papo_api::RestClient, ClientError> {
    let mut round = 1;
    loop {
        settle(session, epoch).await?;
        let credentials = &session.inner.credentials;
        let mut slot = credentials.jar.lock().await;
        session.inner.epochs.validate(epoch.generation)?;
        // The gate may have changed the token's standing while admission was waiting.
        if let Some(refusal) = credentials.renewal.refusal() {
            return Err(refusal);
        }
        // A rotation may have ended unsettled while this waited for the gate.
        if credentials.renewal.must_renew(clock_now(session)) {
            drop(slot);
            if round == ROUNDS {
                return Err(ClientError::Api(papo_api::Error::NotDispatched));
            }
            round += 1;
            continue;
        }
        if let Some(jar) = slot.as_ref()
            && jar.verified_at == Some(epoch.generation)
        {
            return Ok(jar.rest.clone());
        }
        let seen = credentials.renewal.rotations();
        let rest = match slot.as_ref() {
            Some(jar) if jar.verified_at.is_none() => jar.rest.clone(),
            _ => super::stored_transport(session, &epoch.cancel).await?,
        };
        // Superseding the generation stops the identity check, as it stops the request it guards.
        let checked = tokio::select! {
            biased;
            () = epoch.cancel.cancelled() => return Err(ClientError::Superseded),
            checked = refresh_policy(session, epoch, &rest) => checked,
        };
        match checked {
            Ok(()) => {
                renewal::report_refusals(session, &rest);
                *slot = Some(super::credentials::Jar {
                    verified_at: Some(epoch.generation),
                    rest: rest.clone(),
                });
                return Ok(rest);
            }
            Err(error) if round < ROUNDS && renewal::is_rejection(&error) => {
                drop(slot);
                round += 1;
                wait(epoch, renewal::renew(session, Trigger::Rejected { seen })).await?;
            }
            Err(error) => return Err(error),
        }
    }
}

/// Renews first when the stored cookie cannot be presented as it is.
pub(crate) async fn settle(session: &Session, epoch: &Epoch) -> Result<(), ClientError> {
    if session
        .inner
        .credentials
        .renewal
        .must_renew(clock_now(session))
    {
        wait(epoch, renewal::renew(session, Trigger::Due)).await?;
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

fn clock_now(session: &Session) -> std::time::SystemTime {
    session.client.inner.config.clock.now()
}

pub(crate) async fn refresh_policy(
    session: &Session,
    epoch: &Epoch,
    rest: &papo_api::RestClient,
) -> Result<(), ClientError> {
    let who = session.client.inner.request(rest.whoami()).await?;
    if who.id.as_deref().and_then(|id| id.parse().ok()) != Some(session.account().user()) {
        return Err(ClientError::Identity);
    }
    crate::notifications::backend::remember(&session.inner, epoch.generation, who.settings)
}
