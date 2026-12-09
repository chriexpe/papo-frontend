//! Serialized normal-session push commands. Recovery and permanent removal use the same
//! durable records and request settlement, never a mutable current-account lookup.

use super::{
    NotificationError, PushDevice, PushRegistration, answer,
    record::{Answer, Fence, Mutation, Phase, Registration, fingerprint},
};
use crate::{ClientError, Session};
use std::sync::atomic::Ordering;

pub(super) async fn register(
    session: &Session,
    device: PushDevice,
) -> Result<PushRegistration, NotificationError> {
    // A revoked or signing-out session is refused at once, not after queueing behind cleanup.
    validate(session, session.inner.epochs.current().generation)?;
    let _serial = session.client.inner.push.serial.lock().await;
    let epoch = session.inner.epochs.current();
    validate(session, epoch.generation)?;
    let registry = &session.client.inner.registry;
    let records = registry.push_records(session.account().server()).await?;
    let identity = fingerprint(&device.token);
    if records.iter().any(|entry| {
        entry.fingerprint == identity
            && (entry.fence == Fence::Register
                || entry.fence == Fence::Delete && entry.account() == session.account())
    }) {
        return Ok(PushRegistration::TokenFenced);
    }
    if records.iter().any(|entry| {
        entry.active()
            && matches!(
                entry.phase,
                Phase::Unknown | Phase::Registering | Phase::Deleting
            )
    }) {
        return Ok(PushRegistration::CleanupPending);
    }
    for old in records
        .iter()
        .filter(|entry| entry.active() && entry.fingerprint != identity)
    {
        if registry.removal_pending(old.account()).await? {
            return Ok(PushRegistration::CleanupPending);
        }
        let previous = session.client.session(old.account())?;
        let old_epoch = previous.inner.epochs.current();
        let rest = authenticated(&previous, &old_epoch).await?;
        let old_device = retained(&previous, old).await?;
        let (settled, response) = delete(&previous.client, old.clone(), &rest, &old_device).await?;
        if settled.phase != Phase::Deleted {
            if answer(&response, true) == Answer::Unknown || settled.fence != Fence::None {
                return Ok(PushRegistration::Unknown);
            }
            response?;
        }
    }
    validate(session, epoch.generation)?;
    let rest = authenticated(session, &epoch).await?;
    retain(session, &device, &epoch).await?;
    let registration = registry
        .prepare_push(session.inner.credentials.key(), identity, Phase::Prepared)
        .await?;
    validate(session, epoch.generation)?;
    let attempt = registry
        .start_push_attempt(registration, Mutation::Register)
        .await?;
    let response = session
        .client
        .inner
        .request(rest.register_push_device(&device.put_body()?))
        .await;
    let settled = registry
        .finish_push_attempt(attempt, answer(&response, false))
        .await?;
    if settled.phase == Phase::Unknown {
        return Ok(PushRegistration::Unknown);
    }
    if matches!(&response, Err(ClientError::Api(papo_api::Error::Problem { status: 400, problem }))
        if problem.kind() == papo_api::ProblemKind::PushAppUnsupported)
    {
        return Ok(PushRegistration::AppUnsupported);
    }
    response?;
    session.inner.epochs.validate(epoch.generation)?;
    Ok(PushRegistration::Registered)
}

pub(super) async fn unregister(
    session: &Session,
    supplied: Option<PushDevice>,
) -> Result<PushRegistration, NotificationError> {
    let _serial = session.client.inner.push.serial.lock().await;
    let epoch = session.inner.epochs.current();
    validate(session, epoch.generation)?;
    let registry = &session.client.inner.registry;
    let records = registry.push_records(session.account().server()).await?;
    let current = records
        .iter()
        .find(|entry| entry.key == session.inner.credentials.key() && entry.active());
    let (registration, device) = if let Some(device) = supplied {
        let identity = fingerprint(&device.token);
        if current.is_some_and(|entry| entry.fingerprint != identity) {
            return Ok(PushRegistration::CleanupPending);
        }
        retain(session, &device, &epoch).await?;
        let registration = registry
            .prepare_push(session.inner.credentials.key(), identity, Phase::Pending)
            .await?;
        (registration, device)
    } else if let Some(current) = current {
        (current.clone(), retained(session, current).await?)
    } else if records.iter().any(|entry| {
        entry.key == session.inner.credentials.key()
            && matches!(entry.phase, Phase::Retired | Phase::Deleted)
    }) {
        return Ok(PushRegistration::Removed);
    } else {
        return Ok(PushRegistration::Unknown);
    };
    let rest = authenticated(session, &epoch).await?;
    let (settled, response) = delete(&session.client, registration, &rest, &device).await?;
    if settled.phase == Phase::Unknown {
        return Ok(PushRegistration::Unknown);
    }
    if settled.phase == Phase::Deleted {
        return Ok(PushRegistration::Removed);
    }
    response?;
    Ok(PushRegistration::Removed)
}

fn validate(session: &Session, generation: crate::Generation) -> Result<(), ClientError> {
    session.inner.epochs.validate(generation)?;
    if session
        .inner
        .notifications
        .push_closing
        .load(Ordering::Acquire)
    {
        return Err(ClientError::Closed);
    }
    Ok(())
}

/// Admission may read protected credentials. Join it on removal without retaining the
/// task lease through the separately journaled remote push mutation.
async fn authenticated(
    session: &Session,
    epoch: &crate::generation::Epoch,
) -> Result<papo_api::RestClient, ClientError> {
    let _task = session.inner.tasks.token();
    validate(session, epoch.generation)?;
    crate::scoped_request::authenticated(session, epoch).await
}

async fn retained(
    session: &Session,
    registration: &Registration,
) -> Result<PushDevice, ClientError> {
    // StopSession joins protected I/O before cleanup reconstitutes the credential owner.
    // Take the lease before checking revocation so no read can begin after that join.
    let _task = session.inner.tasks.token();
    validate(session, session.inner.epochs.current().generation)?;
    if session.inner.credentials.key() != registration.key {
        return Err(ClientError::Closed);
    }
    let device = session
        .inner
        .credentials
        .retained_push(&session.client.inner.secrets, &session.inner.root)
        .await?
        .ok_or(ClientError::InvalidAuth)?;
    if fingerprint(&device.token) != registration.fingerprint {
        return Err(ClientError::InvalidAuth);
    }
    Ok(device)
}

/// Holds only the bounded protected-store operation in the original session's task set.
/// Remote push requests outlive local revocation through their durable attempt marker.
async fn retain(
    session: &Session,
    device: &PushDevice,
    epoch: &crate::generation::Epoch,
) -> Result<(), ClientError> {
    let _task = session.inner.tasks.token();
    validate(session, epoch.generation)?;
    session
        .inner
        .credentials
        .retain_push(&session.client.inner.secrets, Some(device), &epoch.cancel)
        .await
}

/// Both normal unregister and removal settle the exact original FULL-admitted attempt here.
pub(crate) async fn delete(
    client: &crate::ClientHandle,
    registration: Registration,
    rest: &papo_api::RestClient,
    device: &PushDevice,
) -> Result<(Registration, Result<(), ClientError>), ClientError> {
    if fingerprint(&device.token) != registration.fingerprint {
        return Err(ClientError::InvalidAuth);
    }
    let body = device.delete_body().map_err(|_| ClientError::InvalidAuth)?;
    let attempt = client
        .inner
        .registry
        .start_push_attempt(registration, Mutation::Delete)
        .await?;
    let response = client.inner.request(rest.delete_push_device(&body)).await;
    let settled = client
        .inner
        .registry
        .finish_push_attempt(attempt, answer(&response, true))
        .await?;
    Ok((settled, response))
}
