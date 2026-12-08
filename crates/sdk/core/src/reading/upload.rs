//! Debounced per-channel read uploads; durable points survive cancellation and only current completions are adopted.

use super::{
    counts,
    reconcile_marks::{self, MarkScope},
    upload_evidence::{self, Evidence, Observation},
};
use crate::MessageKey;
use crate::{ClientError, ConnectionState, Session, read_points::ServerReadPoint};
use papo_api::Uuid;
use std::{sync::Arc, time::Duration};
use tokio::sync::Notify;

const DEBOUNCE: Duration = Duration::from_millis(300);
const RETRY: Duration = Duration::from_secs(2);

pub(super) async fn schedule(session: &Session, channel: Uuid) {
    let mut uploads = session.inner.reading.uploads.lock().await;
    if let Some(wake) = uploads.get(&channel) {
        wake.notify_one();
        return;
    }
    if session.is_closed() {
        return;
    }
    let wake = Arc::new(Notify::new());
    uploads.insert(channel, Arc::clone(&wake));
    let token = session.inner.tasks.token();
    let session = session.clone();
    let runtime = session.client.inner.runtime.clone();
    runtime.spawn(async move {
        let _token = token;
        run(&session, channel, &wake).await;
    });
}

async fn run(session: &Session, channel: Uuid, wake: &Notify) {
    let mut connection = session.subscribe_connection();
    let mut delay = DEBOUNCE;
    loop {
        {
            // Report admission uses the same order, so a report cannot lose its wake
            // between the final pending check and removal of this worker's ownership.
            let _serial = session.inner.reading.serial.lock().await;
            if session
                .reading_state(channel)
                .and_then(|state| state.pending())
                .is_none()
            {
                session.inner.reading.uploads.lock().await.remove(&channel);
                return;
            }
        }
        let sleep = tokio::time::sleep(delay);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                biased;
                () = session.inner.root.cancelled() => return,
                () = wake.notified() => sleep.as_mut().reset(tokio::time::Instant::now() + delay),
                result = connection.changed() => { if result.is_err() { return; } },
                () = &mut sleep => break,
            }
        }
        while !matches!(connection.borrow().state, ConnectionState::Online) {
            tokio::select! {
                biased;
                () = session.inner.root.cancelled() => return,
                result = connection.changed() => if result.is_err() { return; },
                () = wake.notified() => {},
            }
        }
        let epoch = session.inner.epochs.current();
        let result = tokio::select! {
            biased;
            () = session.inner.root.cancelled() => return,
            () = epoch.cancel.cancelled() => Err(ClientError::Superseded),
            result = once(session, channel, epoch.generation) => result,
        };
        delay = match result {
            Ok(()) | Err(ClientError::Superseded) => DEBOUNCE,
            Err(ClientError::Closed) if session.is_closed() => return,
            Err(_) => RETRY,
        };
    }
}

fn pending(
    session: &Session,
    generation: crate::Generation,
    channel: Uuid,
) -> Result<Option<(MarkScope, MessageKey)>, ClientError> {
    session.inner.epochs.apply(generation, || {
        let ticket = MarkScope {
            channel,
            generation,
            incarnation: session.inner.reading.positions.revocation_epoch(channel),
        };
        ticket.check(session)?;
        Ok(session
            .reading_state(channel)
            .and_then(|state| state.pending())
            .map(|point| (ticket, point)))
    })?
}

async fn once(
    session: &Session,
    channel: Uuid,
    generation: crate::Generation,
) -> Result<(), ClientError> {
    let Some((ticket, point)) = pending(session, generation, channel)? else {
        return Ok(());
    };
    let connection = session
        .inner
        .reading
        .source
        .lock()
        .await
        .as_ref()
        .filter(|source| source.generation == generation)
        .map(|source| source.connection.clone())
        .ok_or(ClientError::Superseded)?;
    ticket.apply(session, || ())?;
    match session
        .client
        .inner
        .request(connection.rest.read_channel(channel, point.message_id))
        .await
    {
        Ok(()) => {}
        Err(ClientError::Api(
            papo_api::Error::Http { status: 404 } | papo_api::Error::Problem { status: 404, .. },
        )) => {
            // A deleted target cannot be uploaded again; accepting it never advances
            // another account, and the already-durable ordered point remains usable.
            return confirm(session, ticket, point, None).await;
        }
        Err(error) => return Err(error),
    }
    ticket.apply(session, || ())?;
    let base = {
        let _serial = session.inner.reading.serial.lock().await;
        Evidence::capture(session, ticket).await?
    };
    let observation = observe(session, &connection, ticket, base.is_dm()).await;
    confirm(session, ticket, point, Some((base, observation))).await
}

async fn observe(
    session: &Session,
    connection: &crate::reconcile::ResourceConnection,
    ticket: MarkScope,
    direct: bool,
) -> Result<Observation, ClientError> {
    let RemoteMark {
        message,
        recorded_at,
        head,
    } = remote_mark(session, connection, ticket.channel, direct).await?;
    ticket.apply(session, || ())?;
    let head = head.as_ref().map(reconcile_marks::head_point);
    let server = message.map(|message_id| ServerReadPoint {
        message_id,
        recorded_at,
    });
    let resolved = if let Some(server) = &server {
        let state = session.reading_state(ticket.channel).unwrap_or_default();
        reconcile_marks::resolve(session, connection, ticket, server, &state, head).await?
    } else {
        None
    };
    Ok(Observation {
        head: server.as_ref().and(head),
        server,
        resolved,
    })
}

struct RemoteMark {
    message: Option<Uuid>,
    recorded_at: Option<String>,
    head: Option<crate::MessageHead>,
}

async fn remote_mark(
    session: &Session,
    connection: &crate::reconcile::ResourceConnection,
    channel: Uuid,
    direct: bool,
) -> Result<RemoteMark, ClientError> {
    let admission = crate::resource_admission::Admission::new(&session.inner);
    if direct {
        let response = session
            .client
            .inner
            .request(connection.rest.direct_conversation(channel))
            .await?;
        let (dm, _) = admission
            .dms(papo_api::wire::DirectConversationList {
                dms: vec![response],
            })?
            .into_iter()
            .find(|(dm, _)| dm.id == channel)
            .ok_or(ClientError::ResourceData)?;
        Ok(RemoteMark {
            message: dm.last_read_message,
            recorded_at: dm.last_read_at,
            head: dm.last_message,
        })
    } else {
        let channels = session
            .client
            .inner
            .request(connection.rest.channels())
            .await?;
        let mark = admission
            .channels(channels)?
            .into_iter()
            .find(|item| item.id == channel)
            .ok_or(ClientError::NotFound)?;
        Ok(RemoteMark {
            message: mark.last_read_message,
            recorded_at: mark.last_read_at,
            head: mark.last_message,
        })
    }
}

async fn confirm(
    session: &Session,
    ticket: MarkScope,
    point: MessageKey,
    readback: Option<(Evidence, Result<Observation, ClientError>)>,
) -> Result<(), ClientError> {
    let MarkScope {
        channel,
        generation,
        incarnation,
    } = ticket;
    let _serial = session.inner.reading.serial.lock().await;
    ticket.apply(session, || ())?;
    let mut image = (**session.inner.reading.image.borrow()).clone();
    let Some(state) = image.channels.get_mut(&channel) else {
        return Ok(());
    };
    let known = state.uploaded_point.map_or(point, |known| known.max(point));
    let (uploaded, head) = upload_evidence::settle(session, ticket, point, known, readback).await?;
    let unresolved = uploaded
        .created_at_us
        .is_none()
        .then(|| uploaded.server.clone());
    let point = uploaded.point().unwrap_or(known);
    let saved = session
        .client
        .inner
        .registry
        .save_uploaded_read_at(
            Arc::clone(&session.inner),
            channel,
            generation,
            uploaded,
            incarnation,
        )
        .await?;
    if !saved {
        return Ok(());
    }
    ticket.apply(session, || ())?;
    if let Some(head) = head {
        let mut heads = session.inner.reading.heads.lock().await;
        ticket.apply(session, || heads.insert(channel, head))?;
    }
    state.uploaded_point = Some(point);
    if let Some((_, snapshot)) = session
        .inner
        .history
        .snapshots()
        .await
        .into_iter()
        .find(|(id, _)| *id == channel)
    {
        counts::update(
            state,
            &snapshot,
            session
                .inner
                .reading
                .heads
                .lock()
                .await
                .get(&channel)
                .copied(),
        )
        .map_err(|_| ClientError::ResourceData)?;
    }
    {
        let mut marks = session.inner.reading.unresolved.lock().await;
        ticket.apply(session, || {
            if let Some(server) = unresolved {
                marks.insert(channel, server);
            } else {
                marks.remove(&channel);
            }
        })?;
        if marks.contains_key(&channel) {
            counts::unresolved(state);
        }
    }
    image.generation = generation;
    session.inner.reading.publish(&session.inner, image).await
}
