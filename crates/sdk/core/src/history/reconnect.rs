//! Open-channel reconnect overlap; channel admission lives in `history::access` and live
//! events use the existing reconcile journal.

use std::{
    collections::BTreeSet,
    sync::{Arc, atomic::Ordering},
};

use futures_util::{StreamExt, TryStreamExt, stream};
use papo_api::{HistoryOrder, Uuid};

use crate::{
    ClientError, Generation, Session, reconcile::ResourceConnection, session::SessionInner,
};

use super::{
    HistoryError, HistoryHandle,
    channel::{CacheConnection, Channel},
    merge::Ticket,
};

const CONCURRENT_CHANNELS: usize = 4;

pub(crate) async fn refresh(
    session: &SessionInner,
    connection: &ResourceConnection,
    generation: Generation,
) -> Result<(), ClientError> {
    let session_handle = connection.client.session(session.account)?;
    if !std::ptr::eq(Arc::as_ptr(&session_handle.inner), session) {
        return Err(ClientError::Superseded);
    }
    let unread = unread_channels(&session.reading).await;
    let allowed = session.history.admission.read().await.allowed();
    let mut waiting = unread
        .intersection(&allowed)
        .copied()
        .collect::<BTreeSet<_>>();
    let mut selected = Vec::new();
    {
        let channels = session.history.channels.lock().await;
        // An open conversation gets its first page before background unread channels.
        for (id, channel) in channels.iter() {
            if channel.is_open() && allowed.contains(id) && channel.check().is_ok() {
                selected.push(*id);
                waiting.remove(id);
            }
        }
    }
    selected.extend(waiting);
    let cache_connection = CacheConnection {
        cache: Arc::clone(&connection.cache),
        rest: connection.rest.clone(),
        generation,
    };
    let queued: Vec<_> = selected
        .into_iter()
        .map(|id| (id, session.reading.positions.revocation_epoch(id)))
        .collect();
    stream::iter(queued)
        .map(async |(id, incarnation)| {
            let channel = match session.history.verified_channel(id).await {
                Ok(channel) => channel,
                Err(error) if error.is_sealed() || matches!(error, HistoryError::Unverified) => {
                    return Ok(());
                }
                Err(error) => return Err(error.into()),
            };
            if incarnation != session.reading.positions.revocation_epoch(id) {
                return Ok(());
            }
            let result = refresh_channel(
                &session_handle,
                Arc::clone(&channel),
                &cache_connection,
                generation,
            )
            .await;
            // A live removal can retire the SQLite set after admission but before a
            // page finishes. Its stale-cache error belongs only to that old incarnation.
            if channel.check().is_err()
                || incarnation != session.reading.positions.revocation_epoch(id)
            {
                return Ok(());
            }
            match result {
                Err(error) if !error.is_sealed() => Err(error.into()),
                _ => Ok(()),
            }
        })
        .buffer_unordered(CONCURRENT_CHANNELS)
        .try_collect::<()>()
        .await
}

async fn refresh_channel(
    session: &Session,
    channel: Arc<Channel>,
    connection: &CacheConnection,
    generation: Generation,
) -> Result<(), HistoryError> {
    channel.opens.fetch_add(1, Ordering::Relaxed);
    let handle = HistoryHandle {
        session: session.clone(),
        channel,
    };
    let channel = &handle.channel;
    let old_newest = {
        let mut state = channel.state.lock().await;
        handle.check(generation)?;
        state
            .ensure(&connection.cache, *channel.id.as_bytes(), generation)
            .await?;
        // Overlap with a run from before the reconnect. Replayed live arrivals and a
        // foreground newest-page read can already have made a separate run in this epoch.
        state
            .model
            .chunks
            .iter()
            .rev()
            .find(|chunk| !chunk.is_anchor_only() && chunk.generation != generation.get())
            .map(|chunk| {
                let first = chunk.first.key()?;
                let last = chunk.last.key()?;
                Ok::<_, HistoryError>(
                    state
                        .model
                        .order
                        .range(first..=last)
                        .map(|(_, id)| *id)
                        .collect::<BTreeSet<_>>(),
                )
            })
            .transpose()?
            .unwrap_or_default()
    };
    let mut cursor = None;
    for attempt in 0..=3 {
        handle.check(generation)?;
        let ticket = {
            let state = handle.channel.state.lock().await;
            Ticket {
                channel: *handle.channel.id.as_bytes(),
                generation: generation.get(),
                revision: state.model.revision,
                cursor,
                order: HistoryOrder::Desc,
                limit: 100,
            }
        };
        let (page, oldest) = super::fetch::server_page(&handle, connection, ticket).await?;
        let overlap = oldest
            .as_ref()
            .map(|point| point.key().map(|key| old_newest.contains(&key.id_bytes())))
            .transpose()?
            .unwrap_or(false);
        if old_newest.is_empty() || overlap || !page.has_more || attempt == 3 {
            break;
        }
        cursor = oldest;
    }
    super::fetch::pins(&handle, connection, generation).await
}

/// Server heads and durable read points share message ordering; acknowledgement time is irrelevant.
pub(super) async fn unread_channels(reading: &crate::reading::Reading) -> BTreeSet<Uuid> {
    let heads = reading.heads.lock().await;
    let image = reading.image.borrow();
    heads
        .iter()
        .filter_map(|(channel, head)| {
            let point = image
                .channels
                .get(channel)
                .and_then(|state| state.local_point.max(state.uploaded_point));
            (Some(*head) > point).then_some(*channel)
        })
        .collect()
}
