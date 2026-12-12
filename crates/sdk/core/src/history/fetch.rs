//! Generation-fenced page and pin requests; continuity checks and durable cache admission live elsewhere.

use std::sync::Arc;

use papo_api::{HistoryOrder, HistoryQuery};

use crate::{ClientError, Generation};

use super::{
    HistoryClosedReason, HistoryError, HistoryHandle, HistoryPage, HistorySource,
    channel::CacheConnection, merge::Ticket, model::Model, ordering::Point,
};

pub(super) async fn page(
    handle: &HistoryHandle,
    connection: &CacheConnection,
    ticket: Ticket,
) -> Result<HistoryPage, HistoryError> {
    let newest = ticket.cursor.is_none() && ticket.order == HistoryOrder::Desc;
    let (result, _) = server_page(handle, connection, ticket).await?;
    let epoch = handle.session.inner.epochs.current();
    if newest && epoch.generation == result.generation {
        let handle = handle.clone();
        let connection = connection.clone();
        let runtime = handle.session.client.inner.runtime.clone();
        let token = handle.session.inner.tasks.token();
        runtime.spawn(async move {
            let _token = token;
            let result = tokio::select! {
                biased;
                () = handle.session.inner.root.cancelled() => return,
                () = epoch.cancel.cancelled() => return,
                result = pins(&handle, &connection, epoch.generation) => result,
            };
            if let Err(error) = result
                && !matches!(
                    error,
                    HistoryError::Closed(_)
                        | HistoryError::AccessUnknown
                        | HistoryError::Session(ClientError::Superseded)
                        | HistoryError::Cache(
                            crate::CacheError::Superseded | crate::CacheError::Closed
                        )
                )
            {
                if handle.check(epoch.generation).is_err() {
                    return;
                }
                let inner = &handle.session.inner;
                let _ = crate::connection_driver::discard_failed_cache(
                    inner,
                    &handle.session.client,
                    &connection.cache,
                    epoch.generation,
                    &error.into(),
                )
                .await;
                if *inner.resource_recovery.borrow() != Some(epoch.generation) {
                    let _ = handle.session.reconnect_from(Some(epoch.generation));
                }
            }
        });
    }
    Ok(result)
}

pub(super) async fn server_page(
    handle: &HistoryHandle,
    connection: &CacheConnection,
    ticket: Ticket,
) -> Result<(HistoryPage, Option<Point>), HistoryError> {
    let epoch = handle.session.inner.epochs.current();
    let generation = epoch.generation;
    if generation.get() != ticket.generation {
        return Err(ClientError::Superseded.into());
    }
    handle.check(generation)?;
    let cursor = ticket.cursor.as_ref().map(Point::cursor);
    let limit = u8::try_from(ticket.limit).map_err(|_| HistoryError::InvalidPage)?;
    let query = HistoryQuery {
        cursor: cursor.as_ref(),
        order: ticket.order,
        limit: Some(limit),
    };
    let pending = handle.session.inner.history.unscoped.request(generation);
    let response = handle
        .session
        .client
        .inner
        .request(connection.rest.messages(handle.channel.id, &query))
        .await;
    let response = match response {
        Ok(response) => response,
        Err(error) => return Err(rejection(handle, &connection.cache, generation, error).await),
    };
    handle.check(generation)?;
    if response.channel_id.as_deref().map(Model::id).transpose()? != Some(ticket.channel) {
        return Err(HistoryError::InvalidPage);
    }
    let messages = response.messages.ok_or(HistoryError::InvalidPage)?;
    let has_more = response.has_more.ok_or(HistoryError::InvalidPage)?;
    let points = ticket.validate(&messages, has_more)?;
    let oldest_requested = points.last().cloned();
    let mut state = handle.channel.state.lock().await;
    handle.check(generation)?;
    state
        .ensure(&connection.cache, ticket.channel, generation)
        .await?;
    state
        .settle_contradiction(
            &connection.cache,
            &points,
            ticket.channel,
            generation,
            ticket.revision,
        )
        .await?;
    state.model.merge_page(&ticket, &messages, has_more)?;
    if let Err(error) = pending.replay(&mut state.model) {
        state.reset();
        return Err(error);
    }
    if let Err(error) = state
        .persist(&connection.cache, ticket.channel, &epoch)
        .await
    {
        state.reset();
        return Err(error);
    }
    handle
        .session
        .inner
        .epochs
        .apply(generation, || handle.channel.publish(&state, generation))??;
    handle.check(generation)?;
    let messages = points
        .iter()
        .filter_map(|point| {
            let key = point.key().ok()?;
            state
                .model
                .entries
                .get(&key.id_bytes())?
                .message
                .clone()
                .map(Arc::new)
        })
        .collect();
    // The gap follows the page's own terminal boundary. A cursor that previously fell
    // inside a gap is filled by this response, not reported as still unknown.
    let gap = oldest_requested
        .as_ref()
        .map(|last| {
            state
                .model
                .page(Some(last), ticket.order, ticket.limit, generation.get())
        })
        .transpose()?
        .and_then(|page| page.gap);
    Ok((
        HistoryPage {
            generation,
            messages,
            next_cursor: oldest_requested.as_ref().map(Point::cursor),
            source: HistorySource::Server,
            stale: false,
            has_more,
            gap,
        },
        oldest_requested,
    ))
}

pub(super) async fn pins(
    handle: &HistoryHandle,
    connection: &CacheConnection,
    generation: Generation,
) -> Result<(), HistoryError> {
    let epoch = handle.session.inner.epochs.current();
    if epoch.generation != generation {
        return Err(ClientError::Superseded.into());
    }
    let _pins = handle.channel.pins_serial.lock().await;
    handle.check(generation)?;
    let ticket = {
        let mut state = handle.channel.state.lock().await;
        state
            .ensure(&connection.cache, *handle.channel.id.as_bytes(), generation)
            .await?;
        Ticket {
            channel: *handle.channel.id.as_bytes(),
            generation: generation.get(),
            revision: state.model.revision,
            cursor: None,
            order: HistoryOrder::Desc,
            limit: 100,
        }
    };
    let pending = handle.session.inner.history.unscoped.request(generation);
    let response = handle
        .session
        .client
        .inner
        .request(connection.rest.pinned_messages(handle.channel.id))
        .await;
    let response = match response {
        Ok(response) => response,
        Err(error) => return Err(rejection(handle, &connection.cache, generation, error).await),
    };
    handle.check(generation)?;
    if response.channel_id.as_deref().map(Model::id).transpose()? != Some(ticket.channel) {
        return Err(HistoryError::InvalidPage);
    }
    let messages = response.pinned.ok_or(HistoryError::InvalidPage)?;
    let mut state = handle.channel.state.lock().await;
    handle.check(generation)?;
    // A concurrent failed receipt/page commit can reset state while HTTP is pending.
    state
        .ensure(&connection.cache, ticket.channel, generation)
        .await?;
    state.model.pins(&ticket, &messages)?;
    if let Err(error) = pending.replay(&mut state.model) {
        state.reset();
        return Err(error);
    }
    if let Err(error) = state
        .persist(&connection.cache, ticket.channel, &epoch)
        .await
    {
        state.reset();
        return Err(error);
    }
    handle
        .session
        .inner
        .epochs
        .apply(generation, || handle.channel.publish(&state, generation))??;
    Ok(())
}

impl HistoryHandle {
    /// A read mark outside local coverage needs at most one bounded newest-page readback.
    /// Keep the channel incarnation across REST so a 403/404 seals exactly its owner.
    pub(crate) async fn latest_read_point(
        &self,
        connection: &crate::reconcile::ResourceConnection,
        generation: Generation,
        id: crate::Uuid,
    ) -> Result<Option<crate::MessageKey>, HistoryError> {
        self.check(generation)?;
        let page = connection
            .client
            .inner
            .request(connection.rest.messages(
                self.channel.id,
                &HistoryQuery {
                    limit: Some(100),
                    ..HistoryQuery::default()
                },
            ))
            .await;
        let page = match page {
            Ok(page) => page,
            Err(error) => return Err(rejection(self, &connection.cache, generation, error).await),
        };
        self.check(generation)?;
        Ok(
            super::validate_descending_page(self.channel.id, None, 100, &page)?
                .points
                .into_iter()
                .find(|point| point.message_id == id),
        )
    }
}

async fn rejection(
    handle: &HistoryHandle,
    cache: &Arc<crate::AccountCache>,
    generation: Generation,
    error: ClientError,
) -> HistoryError {
    let status = match &error {
        ClientError::Api(
            papo_api::Error::Problem { status, .. } | papo_api::Error::Http { status },
        ) => Some(*status),
        _ => None,
    };
    let current = handle.check(generation);
    let reason = match status {
        Some(403) => HistoryClosedReason::Forbidden,
        Some(404) => HistoryClosedReason::NotFound,
        _ => return current.err().unwrap_or_else(|| error.into()),
    };
    // Quarantine is provisional. A backend refusal still seals this incarnation;
    // deny checks its identity and generation again after acquiring the map.
    if let Err(state) = current
        && !matches!(state, HistoryError::AccessUnknown)
    {
        return state;
    }
    let _state = handle.channel.state.lock().await;
    // Loss of access ends capabilities even when persisting the revocation fails; the
    // admission stays denied, so a later grant writes the marker before admitting anything.
    if let Err(error) = super::access::deny(
        &handle.session.inner,
        &handle.session.client,
        cache,
        handle.channel.id,
        Some(&handle.channel),
        reason,
        generation,
    )
    .await
    {
        return error.into();
    }
    HistoryError::Closed(reason)
}
