//! Server read-mark extraction and deleted-anchor newest-page resolution.
//! Coalescing resource installs and cache unread refreshes live in `reading::reconcile`.

use super::ReadState;
use crate::MessageKey;
use crate::{
    ClientError, ResourceSnapshot, Session, read_points::ServerReadPoint,
    reconcile::ResourceConnection,
};
use papo_api::Uuid;

pub(super) struct Mark {
    pub(super) channel: Uuid,
    pub(super) server: Option<ServerReadPoint>,
    pub(super) head: Option<MessageKey>,
}

pub(super) fn marks(snapshot: &ResourceSnapshot) -> Vec<Mark> {
    snapshot
        .channels
        .iter()
        .map(|channel| {
            (
                channel.id,
                channel.last_read_message,
                channel.last_read_at.as_ref(),
                channel.last_message.as_ref(),
            )
        })
        .chain(snapshot.dms.iter().map(|dm| {
            (
                dm.id,
                dm.last_read_message,
                dm.last_read_at.as_ref(),
                dm.last_message.as_ref(),
            )
        }))
        .map(|(channel, message, recorded_at, head)| Mark {
            channel,
            server: message.map(|message_id| ServerReadPoint {
                message_id,
                recorded_at: recorded_at.cloned(),
            }),
            head: head.map(head_point),
        })
        .collect()
}

pub(super) fn head_point(head: &crate::MessageHead) -> MessageKey {
    MessageKey {
        message_id: head.id,
        created_at_us: head.created_at_us,
    }
}

/// Connection generation and channel authority that own one asynchronous read-mark lookup or upload.
#[derive(Clone, Copy)]
pub(super) struct MarkScope {
    pub(super) channel: Uuid,
    pub(super) generation: crate::Generation,
    pub(super) incarnation: u64,
}

impl MarkScope {
    pub(super) fn check(self, session: &Session) -> Result<(), ClientError> {
        if session
            .inner
            .reading
            .positions
            .check_writable(self.channel, self.generation, self.incarnation)
            .is_some()
        {
            return Err(ClientError::Superseded);
        }
        Ok(())
    }

    /// Denials and grants use the same epoch lock for their synchronous state changes.
    pub(super) fn apply<T>(
        self,
        session: &Session,
        action: impl FnOnce() -> T,
    ) -> Result<T, ClientError> {
        session.inner.epochs.apply(self.generation, || {
            self.check(session)?;
            Ok(action())
        })?
    }
}

/// A deleted anchor with a previously resolved key stays ordered. The pinned protocol
/// has no lookup-by-id endpoint: at most one newest-page read is attempted when absent.
/// Failure to find it is unknown, never a fabricated ordering from `recorded_at`.
pub(super) async fn resolve(
    session: &Session,
    connection: &ResourceConnection,
    scope: MarkScope,
    server: &ServerReadPoint,
    state: &ReadState,
    head: Option<MessageKey>,
) -> Result<Option<MessageKey>, ClientError> {
    if let Cached::Resolved(point) = cached(None, server, state, head)? {
        return Ok(Some(point));
    }
    // A cold disk row can resolve an older or deleted mark even when the newest page
    // does not contain it. Load it only on this asynchronous resolution path.
    let (history, snapshot) = session
        .history_for_readback(
            scope.channel,
            &connection.cache,
            scope.generation,
            scope.incarnation,
        )
        .await
        .map_err(readback_error)?;
    match cached(Some(&snapshot), server, state, head)? {
        Cached::Resolved(point) => return Ok(Some(point)),
        Cached::Deleted => return Ok(None),
        Cached::Unknown => {}
    }
    history
        .latest_read_point(connection, scope.generation, server.message_id)
        .await
        .map_err(readback_error)
}

// A request can be interrupted by a temporary quarantine before its caller
// observes the grant. Its old response does not invalidate the socket generation.
fn readback_error(error: crate::HistoryError) -> ClientError {
    if error.is_sealed() || matches!(error, crate::HistoryError::Unverified) {
        ClientError::Superseded
    } else {
        error.into()
    }
}

pub(super) enum Cached {
    Resolved(MessageKey),
    Deleted,
    Unknown,
}

/// A known uploaded/local point remains usable after deletion. Unknown evidence may be
/// resolved later, outside the resource writer, using the latest server page.
pub(super) fn cached(
    snapshot: Option<&crate::HistorySnapshot>,
    server: &ServerReadPoint,
    state: &ReadState,
    head: Option<MessageKey>,
) -> Result<Cached, ClientError> {
    for point in [state.local_point, state.uploaded_point, head]
        .into_iter()
        .flatten()
    {
        if point.message_id == server.message_id {
            return Ok(Cached::Resolved(point));
        }
    }
    let Some(cached) = snapshot else {
        return Ok(Cached::Unknown);
    };
    Ok(
        match cached
            .locate(server.message_id)
            .map_err(|_| ClientError::ResourceData)?
        {
            crate::LocatedMessage::Held { key, .. } => Cached::Resolved(key),
            crate::LocatedMessage::Deleted => Cached::Deleted,
            crate::LocatedMessage::Unknown => Cached::Unknown,
        },
    )
}
