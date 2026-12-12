//! Marking server channels read on request: every one at once (a server card's "Mark all as
//! read") or a single one (a channel's "Mark channel as read"), through the same read state
//! visible reports advance: the durable local point, the published reading image and the
//! debounced per-channel upload. Direct conversations are left as they are. The backend has no
//! server-wide read call, so each channel uploads its own mark.

use std::{collections::BTreeMap, sync::Arc};

use papo_api::Uuid;

use super::{ReadState, ReadingError, UnreadCount, counts, upload};
use crate::{HistorySnapshot, MessageKey, Session, catch_up_store::MarkedRead};

impl Session {
    /// Marks every server channel with a message after its read point read, up to the newest
    /// message this account knows of in it. Each channel's catch-up block (⌛) is cleared, as
    /// reading it to the end would; direct conversations are not touched. The marks are
    /// committed with FULL before this returns and upload in the background, like a visible
    /// report's; another device sees them when it next reads the channel list (read points
    /// have no live event). A channel whose access is being checked or was revoked is left
    /// out. Returns how many channels it marked.
    /// # Errors
    /// Returns a stale or revoked session, or a storage failure.
    pub async fn mark_all_read(&self) -> Result<usize, ReadingError> {
        let session = self.clone();
        let token = self.inner.tasks.token();
        self.client
            .dispatch(async move {
                let _token = token;
                Ok(mark(&session, MarkScope::Every).await)
            })
            .await
            .map_err(ReadingError::from)?
    }

    /// Marks one server channel read up to the newest message this account knows of in it,
    /// by the rules of [`Session::mark_all_read`]: its catch-up block is cleared, the mark is
    /// committed with FULL before this returns and uploads in the background. Returns false
    /// when there was nothing to mark: the channel is already read, unknown to the account's
    /// channel list (direct conversations included), or its access is being checked.
    /// # Errors
    /// Returns a stale or revoked session, or a storage failure.
    pub async fn mark_channel_read(&self, channel: Uuid) -> Result<bool, ReadingError> {
        let session = self.clone();
        let token = self.inner.tasks.token();
        let marked = self
            .client
            .dispatch(async move {
                let _token = token;
                Ok(mark(&session, MarkScope::One(channel)).await)
            })
            .await
            .map_err(ReadingError::from)??;
        Ok(marked == 1)
    }
}

/// Which server channels a request marks.
#[derive(Clone, Copy)]
enum MarkScope {
    Every,
    One(Uuid),
}

impl MarkScope {
    fn includes(self, channel: Uuid) -> bool {
        match self {
            Self::Every => true,
            Self::One(only) => only == channel,
        }
    }
}

async fn mark(session: &Session, scope: MarkScope) -> Result<usize, ReadingError> {
    let _serial = session.inner.reading.serial.lock().await;
    let generation = session.generation();
    session.inner.epochs.validate(generation)?;
    // Only this connection's histories count: an older one could publish a wrong exact count.
    let snapshots: BTreeMap<Uuid, Arc<HistorySnapshot>> = session
        .inner
        .history
        .snapshots()
        .await
        .into_iter()
        .filter(|(_, snapshot)| snapshot.generation == generation)
        .collect();
    let marks = unread_marks(session, generation, scope, &snapshots).await;
    if marks.is_empty() {
        return Ok(0);
    }
    let marks = session
        .client
        .inner
        .registry
        .commit_marked_read(Arc::clone(&session.inner), generation, marks)
        .await?;
    session.inner.epochs.validate(generation)?;
    if marks.is_empty() {
        return Ok(0);
    }
    session.inner.reading.apply_catch_up_updates(
        &session.inner,
        generation,
        marks
            .iter()
            .map(|mark| (mark.channel, mark.catch_up.clone()))
            .collect(),
        false,
    )?;
    publish(session, generation, &marks, &snapshots).await?;
    for mark in &marks {
        upload::schedule(session, mark.channel).await;
    }
    Ok(marks.len())
}

/// Every server channel in `scope` whose newest known message is past its read point, with the
/// point to move to and its catch-up state cleared to there. The newest known message is the
/// later of the channel list's head and the last message this connection's history holds,
/// which live messages extend. A fenced channel (access being checked, or revoked) is left out.
async fn unread_marks(
    session: &Session,
    generation: crate::Generation,
    scope: MarkScope,
    snapshots: &BTreeMap<Uuid, Arc<HistorySnapshot>>,
) -> Vec<MarkedRead> {
    let channels: Vec<Uuid> = session
        .inner
        .resources
        .borrow()
        .channels
        .iter()
        .map(|channel| channel.id)
        .filter(|channel| scope.includes(*channel))
        .collect();
    let heads = session.inner.reading.heads.lock().await.clone();
    let image = Arc::clone(&session.inner.reading.image.borrow());
    let positions = &session.inner.reading.positions;
    channels
        .into_iter()
        .filter_map(|channel| {
            let history_newest = snapshots
                .get(&channel)
                .and_then(|snapshot| snapshot.messages.last())
                .and_then(|message| MessageKey::from_message(message).ok());
            let head = heads.get(&channel).copied().max(history_newest)?;
            let read = image.channels.get(&channel).and_then(ReadState::point);
            if read.is_some_and(|point| point >= head)
                || positions
                    .check_current_channel(channel, generation)
                    .is_some()
            {
                return None;
            }
            let mut catch_up = session
                .inner
                .reading
                .catch_up_state_for(channel)
                .unwrap_or_default();
            // As reading to the end would: no skipped block is left before the head.
            catch_up.clear(Some(head));
            Some(MarkedRead {
                channel,
                point: head,
                catch_up,
            })
        })
        .collect()
}

/// Publishes the marked channels' new points with their counts, by the rules visible reports
/// (an open history) and reconnects (only the channel's head) use.
async fn publish(
    session: &Session,
    generation: crate::Generation,
    marks: &[MarkedRead],
    snapshots: &BTreeMap<Uuid, Arc<HistorySnapshot>>,
) -> Result<(), ReadingError> {
    let unresolved = session.inner.reading.unresolved.lock().await.clone();
    let mut image = (**session.inner.reading.image.borrow()).clone();
    image.generation = generation;
    for mark in marks {
        let state = image.channels.entry(mark.channel).or_default();
        state.local_point = state.local_point.max(Some(mark.point));
        if let Some(snapshot) = snapshots.get(&mark.channel) {
            counts::update(state, snapshot, Some(mark.point))?;
        } else {
            // Only the head is known, and the point is now there: nothing known is unread,
            // which stays a lower bound, as `reading::reconcile` counts such a channel.
            state.unread_count = UnreadCount::AtLeast(0);
            state.first_unread = None;
        }
        if unresolved.contains_key(&mark.channel) {
            counts::unresolved(state);
        }
    }
    session.inner.reading.publish(&session.inner, image).await?;
    Ok(())
}
