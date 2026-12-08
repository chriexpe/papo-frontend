//! The reading owner's resource source and the per-channel evidence observed before an upload readback.

use super::reconcile_marks::MarkScope;
use crate::{
    ChannelRecord, ClientError, DirectRecord, Generation, MessageKey, ResourceSnapshot,
    ResourceTable, ServerReadPoint, Session, read_points::UploadedPoint,
    reconcile::ResourceConnection,
};
use std::sync::Arc;

/// Installed with the reading image under the reading writer. Resource observers receive
/// the public snapshot later. These persistent tables share the installed source rows.
pub(super) struct Source {
    pub(super) generation: Generation,
    pub(super) connection: ResourceConnection,
    channels: ResourceTable<ChannelRecord>,
    dms: ResourceTable<DirectRecord>,
}

impl Source {
    pub(super) fn new(snapshot: &ResourceSnapshot, connection: &ResourceConnection) -> Self {
        Self {
            generation: snapshot.generation,
            connection: connection.clone(),
            channels: snapshot.channels.clone(),
            dms: snapshot.dms.clone(),
        }
    }
}

pub(super) struct Evidence {
    channel: Option<Arc<ChannelRecord>>,
    dm: Option<Arc<DirectRecord>>,
    head: Option<MessageKey>,
    unresolved: Option<ServerReadPoint>,
    uploaded: Option<MessageKey>,
}

impl Evidence {
    /// Call under reading.serial so the row, head and already accepted server mark agree.
    pub(super) async fn capture(session: &Session, ticket: MarkScope) -> Result<Self, ClientError> {
        let reading = &session.inner.reading;
        let (channel, dm) = {
            let source = reading.source.lock().await;
            let source = source
                .as_ref()
                .filter(|s| s.generation == ticket.generation)
                .ok_or(ClientError::Superseded)?;
            (
                source.channels.get_arc(ticket.channel),
                source.dms.get_arc(ticket.channel),
            )
        };
        Ok(Self {
            channel,
            dm,
            head: reading.heads.lock().await.get(&ticket.channel).copied(),
            unresolved: reading
                .unresolved
                .lock()
                .await
                .get(&ticket.channel)
                .cloned(),
            uploaded: session
                .reading_state(ticket.channel)
                .and_then(|state| state.uploaded_point),
        })
    }

    pub(super) fn is_dm(&self) -> bool {
        self.dm.is_some()
    }

    fn matches(&self, current: &Self) -> bool {
        // Holding the old Arc prevents a changed-then-restored row from matching by value or address.
        self.channel.as_ref().map(Arc::as_ptr) == current.channel.as_ref().map(Arc::as_ptr)
            && self.dm.as_ref().map(Arc::as_ptr) == current.dm.as_ref().map(Arc::as_ptr)
            && self.head == current.head
            && self.unresolved == current.unresolved
            && self.uploaded == current.uploaded
    }
}

pub(super) struct Observation {
    pub(super) server: Option<ServerReadPoint>,
    pub(super) resolved: Option<MessageKey>,
    pub(super) head: Option<MessageKey>,
}

impl Observation {
    fn accepted(
        self,
        known: MessageKey,
        prior_unresolved: Option<ServerReadPoint>,
    ) -> UploadedPoint {
        let point = self.resolved.map_or(known, |remote| known.max(remote));
        let recorded_at = self
            .server
            .as_ref()
            .filter(|server| server.message_id == point.message_id)
            .and_then(|server| server.recorded_at.clone());
        let prior_unresolved = prior_unresolved.filter(|server| {
            server.message_id != point.message_id
                && self
                    .resolved
                    .is_none_or(|key| key.message_id != server.message_id)
        });
        let unresolved = self
            .server
            .filter(|_| self.resolved.is_none())
            .or(prior_unresolved);
        UploadedPoint {
            created_at_us: unresolved.is_none().then_some(point.created_at_us),
            server: unresolved.unwrap_or(ServerReadPoint {
                message_id: point.message_id,
                recorded_at,
            }),
            known_point: Some(point),
        }
    }
}

/// Final admission under reading.serial, after both the metadata and any history GET.
/// A readback superseded by a newer channel observation can only confirm the original PUT.
pub(super) async fn settle(
    session: &Session,
    ticket: MarkScope,
    put: MessageKey,
    known: MessageKey,
    readback: Option<(Evidence, Result<Observation, ClientError>)>,
) -> Result<(UploadedPoint, Option<MessageKey>), ClientError> {
    if let Some((before, result)) = readback {
        let current = Evidence::capture(session, ticket).await?;
        if before.matches(&current) {
            let observation = result?;
            let head = observation.head;
            return Ok((observation.accepted(known, current.unresolved), head));
        }
    }
    Ok((acknowledge(session, ticket, put, known).await?, None))
}

/// The PUT succeeded. Keep newer server evidence, even when its ID is already resolved
/// and only its ordered high-water mark is represented in the public reading image.
async fn acknowledge(
    session: &Session,
    ticket: MarkScope,
    point: MessageKey,
    known: MessageKey,
) -> Result<UploadedPoint, ClientError> {
    let unresolved = session
        .inner
        .reading
        .unresolved
        .lock()
        .await
        .get(&ticket.channel)
        .cloned();
    let mut saved = if let Some(server) = unresolved {
        UploadedPoint {
            server,
            created_at_us: None,
            known_point: Some(known),
        }
    } else {
        session
            .client
            .inner
            .registry
            .load_channel_read_points(session.account(), ticket.channel)
            .await?
            .and_then(|row| row.uploaded)
            .filter(|saved| saved.created_at_us.is_some())
            .unwrap_or(UploadedPoint {
                server: ServerReadPoint {
                    message_id: point.message_id,
                    recorded_at: None,
                },
                created_at_us: Some(point.created_at_us),
                known_point: None,
            })
    };
    if saved.server.message_id == point.message_id {
        saved.created_at_us = Some(point.created_at_us);
    }
    saved.known_point = saved.point().max(Some(known));
    Ok(saved)
}
