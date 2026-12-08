//! Bounded resumable full-message hydration using actual history pages; never installs timeline coverage or read state.

use super::{SearchError, SearchHit, SearchTarget};
use crate::{
    Generation, HistoryCursor, HistoryError, HistoryHandle, HistoryQuery, Message, Session, Uuid,
};
use std::{collections::VecDeque, sync::Arc};
use tokio_util::sync::CancellationToken;

struct CachedMessage {
    generation: Generation,
    channel: Uuid,
    incarnation: u64,
    message_id: Uuid,
    message: Arc<Message>,
}

pub(crate) struct DetachedStore {
    slots: Arc<tokio::sync::Semaphore>,
    entries: tokio::sync::Mutex<VecDeque<CachedMessage>>,
}
impl Default for DetachedStore {
    fn default() -> Self {
        Self {
            slots: Arc::new(tokio::sync::Semaphore::new(2)),
            entries: tokio::sync::Mutex::new(VecDeque::new()),
        }
    }
}
/// One detached full-message hydration turn. Pending work can resume using its request handle.
#[derive(Clone)]
pub enum DetachedMessageUpdate {
    /// Full backend message, without canonical history coverage.
    Ready(Arc<Message>),
    /// Four pages examined; another explicitly requested turn can continue.
    Pending,
    /// Backend history ended without this message, e.g. it was deleted.
    Unavailable,
}
struct Position {
    cursor: Option<HistoryCursor>,
    finished: bool,
}
/// Resumable original-message lookup. The pinned backend has no message-ID/context endpoint.
/// At most four real pages/turn, two concurrent hydrations/account and 32 retained messages/account.
pub struct DetachedMessageRequest {
    source: DetachedMessageSource,
    target: SearchTarget,
    position: tokio::sync::Mutex<Position>,
    cancel: CancellationToken,
}
/// The account session and channel incarnation that admitted one detached search result.
#[derive(Clone)]
pub struct DetachedMessageSource {
    session: Session,
    channel: Uuid,
    incarnation: u64,
}

impl DetachedMessageSource {
    /// Whether the original session and channel incarnation still exist. A temporary
    /// disconnect keeps the identity valid.
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.check_incarnation().is_ok()
    }

    /// Opens local observation of the source channel when access is verified. No history
    /// page is fetched and the detached payload is never admitted as chronological evidence.
    ///
    /// # Errors
    /// Returns a permanent source closure or a local history error.
    pub async fn history(&self) -> Result<HistoryHandle, HistoryError> {
        let mut changes = self.session.inner.history.subscribe_changes();
        // A detached search need not have created a channel cell. A grant of a
        // previously unopened channel is observable through the resource publisher.
        let mut resources = self.session.subscribe_resources();
        loop {
            changes.borrow_and_update();
            resources.borrow_and_update();
            self.check_incarnation()?;
            let result = self.session.history(self.channel).await;
            self.check_incarnation()?;
            match result {
                Err(HistoryError::Session(crate::ClientError::Superseded)) => {}
                Err(HistoryError::AccessUnknown | HistoryError::Unverified) => {
                    tokio::select! {
                        biased;
                        () = self.session.inner.root.cancelled() => {
                            return Err(HistoryError::Closed(crate::HistoryClosedReason::AccountClosed));
                        }
                        result = resources.changed() => {
                            result.map_err(|_| HistoryError::Closed(crate::HistoryClosedReason::AccountClosed))?;
                        }
                        result = changes.changed() => {
                            result.map_err(|_| HistoryError::Closed(crate::HistoryClosedReason::AccountClosed))?;
                        }
                    }
                }
                result => return result,
            }
        }
    }

    fn validate_request(&self, generation: Generation) -> Result<(), SearchError> {
        self.session.inner.epochs.validate(generation)?;
        self.check_incarnation().map_err(|_| SearchError::Canceled)
    }

    fn check_incarnation(&self) -> Result<(), HistoryError> {
        if self.session.is_closed() {
            return Err(HistoryError::Closed(
                crate::HistoryClosedReason::AccountClosed,
            ));
        }
        if let Some(crate::reading::positions::ChannelFence::Closed(reason)) = self
            .session
            .inner
            .reading
            .positions
            .check_writable(self.channel, self.session.generation(), self.incarnation)
        {
            return Err(HistoryError::Closed(reason));
        }
        Ok(())
    }
}

impl Session {
    /// Starts detached hydration without opening or changing a timeline window.
    /// # Errors
    /// Returns foreign/stale result or unavailable original channel.
    pub fn hydrate_search_hit(
        &self,
        hit: &SearchHit,
    ) -> Result<DetachedMessageRequest, SearchError> {
        let target = self.search_target(hit)?;
        Ok(DetachedMessageRequest {
            source: DetachedMessageSource {
                session: self.clone(),
                channel: target.channel,
                incarnation: self
                    .inner
                    .reading
                    .positions
                    .revocation_epoch(target.channel),
            },
            target,
            position: tokio::sync::Mutex::new(Position {
                cursor: None,
                finished: false,
            }),
            cancel: self.inner.epochs.current().cancel.child_token(),
        })
    }
}
impl DetachedMessageRequest {
    /// Identity of the session and channel that admitted this request.
    #[must_use]
    pub fn source(&self) -> DetachedMessageSource {
        self.source.clone()
    }

    /// Cancels this hydration without canceling its search query or session.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }
    /// Advances one bounded turn, preserving backend cursors verbatim across Pending results.
    /// # Errors
    /// Returns canceled/stale account or malformed/backend history response.
    pub async fn next_batch(&self) -> Result<DetachedMessageUpdate, SearchError> {
        let source = self.source.clone();
        let target = self.target.clone();
        let cancel = self.cancel.clone();
        let mut position = self.position.lock().await;
        let initial = position.cursor.clone();
        let finished = position.finished;
        if finished {
            return Ok(DetachedMessageUpdate::Unavailable);
        }
        let guard = CancelOnDrop(CancellationToken::new());
        let dropped = guard.0.clone();
        let (update, cursor) = self
            .source
            .session
            .client
            .dispatch(async move {
                let work = fetch(&source, &target, initial, &cancel);
                Ok(tokio::select! {
                    biased;
                    () = dropped.cancelled() => Err(SearchError::Canceled),
                    result = work => result,
                })
            })
            .await??;
        self.source.validate_request(self.target.generation)?;
        position.cursor = cursor;
        position.finished = !matches!(update, DetachedMessageUpdate::Pending);
        Ok(update)
    }
}
struct CancelOnDrop(CancellationToken);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
impl Drop for DetachedMessageRequest {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
async fn fetch(
    source: &DetachedMessageSource,
    target: &SearchTarget,
    mut cursor: Option<HistoryCursor>,
    cancel: &CancellationToken,
) -> Result<(DetachedMessageUpdate, Option<HistoryCursor>), SearchError> {
    let session = &source.session;
    let work = async {
        let store = &session.inner.detached;
        let _slot = Arc::clone(&store.slots)
            .acquire_owned()
            .await
            .map_err(|_| crate::ClientError::Closed)?;
        source.validate_request(target.generation)?;
        {
            let mut entries = store.entries.lock().await;
            entries.retain(|entry| entry.generation == target.generation);
            if let Some(index) = entries.iter().position(|entry| {
                entry.message_id == target.message
                    && entry.channel == target.channel
                    && entry.incarnation == source.incarnation
            }) {
                let entry = entries.remove(index).ok_or(SearchError::InvalidData)?;
                let message = Arc::clone(&entry.message);
                entries.push_back(entry);
                return Ok((DetachedMessageUpdate::Ready(message), cursor));
            }
        }
        let epoch = session.inner.epochs.current();
        let rest = crate::scoped_request::authenticated(session, &epoch).await?;
        for _ in 0..4 {
            let page = session
                .client
                .inner
                .request(rest.messages(
                    target.channel,
                    &HistoryQuery {
                        cursor: cursor.as_ref(),
                        limit: Some(100),
                        ..Default::default()
                    },
                ))
                .await?;
            source.validate_request(target.generation)?;
            if page.channel_id.as_deref().and_then(|id| id.parse().ok()) != Some(target.channel) {
                return Err(SearchError::InvalidData);
            }
            let messages = page.messages.unwrap_or_default();
            if messages.len() > 100 {
                return Err(SearchError::InvalidData);
            }
            validate_page(target, cursor.as_ref(), &messages)?;
            if let Some(message) = messages.iter().find(|message| {
                message.id.as_deref().and_then(|id| id.parse().ok()) == Some(target.message)
            }) {
                let message = Arc::new(message.clone());
                let mut entries = store.entries.lock().await;
                source.validate_request(target.generation)?;
                entries.retain(|entry| {
                    entry.message_id != target.message || entry.channel != target.channel
                });
                entries.push_back(CachedMessage {
                    generation: target.generation,
                    channel: target.channel,
                    incarnation: source.incarnation,
                    message_id: target.message,
                    message: Arc::clone(&message),
                });
                if entries.len() > 32 {
                    entries.pop_front();
                }
                return Ok((DetachedMessageUpdate::Ready(message), cursor));
            }
            if page.has_more != Some(true) {
                return Ok((DetachedMessageUpdate::Unavailable, cursor));
            }
            let next = messages
                .last()
                .and_then(Message::cursor)
                .ok_or(SearchError::InvalidData)?;
            if cursor.as_ref() == Some(&next) {
                return Err(SearchError::InvalidData);
            }
            cursor = Some(next);
        }
        Ok((DetachedMessageUpdate::Pending, cursor))
    };
    tokio::select! {biased;()=cancel.cancelled()=>Err(SearchError::Canceled),result=work=>result}
}

fn validate_page(
    target: &SearchTarget,
    cursor: Option<&HistoryCursor>,
    messages: &[Message],
) -> Result<(), SearchError> {
    let key = |cursor: &HistoryCursor| {
        crate::MessageKey::from_cursor(cursor).map_err(|_| SearchError::InvalidData)
    };
    let mut previous = cursor.map(key).transpose()?;
    for message in messages {
        if message.channel_id.as_deref().and_then(|id| id.parse().ok()) != Some(target.channel) {
            return Err(SearchError::InvalidData);
        }
        let cursor = message.cursor().ok_or(SearchError::InvalidData)?;
        let current = key(&cursor)?;
        if previous.is_some_and(|previous| current >= previous) {
            return Err(SearchError::InvalidData);
        }
        if current.message_id == target.message
            && current
                != crate::MessageKey::parse(&target.created_at, &target.message.to_string())
                    .map_err(|_| SearchError::InvalidData)?
        {
            return Err(SearchError::InvalidData);
        }
        previous = Some(current);
    }
    Ok(())
}
