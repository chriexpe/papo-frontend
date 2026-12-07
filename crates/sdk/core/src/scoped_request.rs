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
        // Refused once, the stored cookie is never presented again: it may be a replaced one.
        if let Some(refusal) = session.inner.renewal.refusal() {
            return Err(refusal);
        }
        let mut verified = session.inner.verified_rest.lock().await;
        session.inner.epochs.validate(epoch.generation)?;
        if let Some((generation, rest)) = &*verified
            && *generation == epoch.generation
        {
            return Ok(rest.clone());
        }
        // A rotation may have ended unsettled while this waited for the gate.
        if session.inner.renewal.must_renew(clock_now(session)) {
            drop(verified);
            if round == ROUNDS {
                return Err(ClientError::Api(papo_api::Error::NotDispatched));
            }
            round += 1;
            continue;
        }
        let seen = session.inner.renewal.rotations();
        let secret = session
            .inner
            .read_secret(&session.client.inner.secrets, &epoch.cancel)
            .await?
            .ok_or(ClientError::SignedOut)?;
        let rest = session
            .client
            .inner
            .transport(&session.inner.address, Some(secret.expose()))?;
        // Superseding the generation stops the identity check, as it stops the request it guards.
        let checked = tokio::select! {
            biased;
            () = epoch.cancel.cancelled() => return Err(ClientError::Superseded),
            checked = refresh_policy(session, epoch, &rest) => checked,
        };
        match checked {
            Ok(()) => {
                renewal::report_refusals(session, &rest);
                *verified = Some((epoch.generation, rest.clone()));
                return Ok(rest);
            }
            Err(error) if round < ROUNDS && renewal::is_rejection(&error) => {
                drop(verified);
                round += 1;
                wait(epoch, renewal::renew(session, Trigger::Rejected { seen })).await?;
            }
            Err(error) => return Err(error),
        }
    }
}

/// Renews first when the stored cookie cannot be presented as it is.
pub(crate) async fn settle(session: &Session, epoch: &Epoch) -> Result<(), ClientError> {
    if session.inner.renewal.must_renew(clock_now(session)) {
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
