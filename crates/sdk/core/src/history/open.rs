//! Restore one admitted history incarnation for a public handle or a read-mark readback.
//! Channel residency and access policy remain in their canonical stores.

use super::{HistoryError, HistoryHandle, channel::Channel};
use crate::{AccountCache, Generation, Session, Uuid};
use std::sync::{Arc, atomic::Ordering};

impl Session {
    /// Open this account's history once accepted resource evidence in this session grants
    /// `read_channel` (or DM access). Opening restores only this channel's cache; channel
    /// metadata or cached permissions alone never authorize it.
    /// # Errors
    /// Returns `Unverified` before any accepted grant, `AccessUnknown` while permission
    /// evidence is incomplete, `Closed` after a denial, stale generation or sanitized cache
    /// failures.
    pub async fn history(&self, channel: Uuid) -> Result<HistoryHandle, HistoryError> {
        let session = self.clone();
        self.client
            .dispatch(async move {
                let result = async {
                    let epoch = session.inner.epochs.current();
                    session.inner.epochs.validate(epoch.generation)?;
                    let store = &session.inner.history;
                    let connection = store
                        .connection
                        .read()
                        .await
                        .clone()
                        .ok_or(HistoryError::Unverified)?;
                    let channel = store.verified_channel(channel).await?;
                    channel.last_access.store(
                        store.access.fetch_add(1, Ordering::Relaxed),
                        Ordering::Relaxed,
                    );
                    session
                        .restore_history(&channel, &connection.cache, epoch.generation)
                        .await?;
                    if session
                        .client
                        .inner
                        .media
                        .opened(session.account(), channel.id)
                        .await
                        .is_err()
                    {
                        session
                            .client
                            .inner
                            .disk_status
                            .send_replace(crate::DiskStatus::Fault(crate::DiskFault::Media));
                    }
                    channel.opens.fetch_add(1, Ordering::Relaxed);
                    Ok(HistoryHandle {
                        session: session.clone(),
                        channel,
                    })
                }
                .await;
                Ok(result)
            })
            .await
            .map_err(HistoryError::from)?
    }

    async fn restore_history(
        &self,
        channel: &Channel,
        cache: &AccountCache,
        generation: Generation,
    ) -> Result<(), HistoryError> {
        self.inner.epochs.validate(generation)?;
        channel.check()?;
        let mut state = channel.state.lock().await;
        state
            .ensure(cache, *channel.id.as_bytes(), generation)
            .await?;
        self.inner
            .epochs
            .apply(generation, || channel.initialize(&state, generation))?
    }

    /// Restore an admitted reading anchor without opening a conversation or changing its LRU.
    pub(crate) async fn history_for_readback(
        &self,
        channel: Uuid,
        cache: &AccountCache,
        generation: Generation,
        incarnation: u64,
    ) -> Result<(HistoryHandle, Arc<super::HistorySnapshot>), HistoryError> {
        let channel = self.inner.history.verified_channel(channel).await?;
        // Once this Arc is captured a later denial can seal only this handle. Before
        // restoring it, reject obsolete work that found a replacement during lookup.
        if self
            .inner
            .reading
            .positions
            .check_writable(channel.id, generation, incarnation)
            .is_some()
        {
            return Err(crate::ClientError::Superseded.into());
        }
        self.restore_history(&channel, cache, generation).await?;
        let snapshot = self
            .inner
            .epochs
            .apply(generation, || channel.subscribe())??
            .snapshot;
        channel.opens.fetch_add(1, Ordering::Relaxed);
        Ok((
            HistoryHandle {
                session: self.clone(),
                channel,
            },
            snapshot,
        ))
    }
}
