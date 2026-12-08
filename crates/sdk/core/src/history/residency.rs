//! Idle canonical-history eviction and payload-free inspection; disk deletion and access policy live elsewhere.

use super::{
    HistoryBudget, HistoryDiagnostics,
    channel::{Channel, HistoryStore},
    message_key::MessageKey,
    model::Entry,
};
use crate::{ClientError, Session};
use std::{
    mem::size_of,
    sync::{Arc, atomic::Ordering},
};

const INDEX_ENTRY_OVERHEAD_BYTES: usize = 64;
const CHUNK_METADATA_ESTIMATE_BYTES: usize = 256;
const UUID_BYTES: usize = 16;

impl HistoryStore {
    /// Enforce idle limits after reading has consumed accepted snapshots.
    pub(crate) async fn trim(&self, budget: HistoryBudget) {
        self.sweep(Some(budget), None).await;
    }

    /// Capture the retained idle set and evict from that same admission transaction.
    /// Only reported in-flight channels need a later read of their protected state.
    async fn sweep(
        &self,
        budget: Option<HistoryBudget>,
        mut protected: Option<&mut Vec<Arc<Channel>>>,
    ) -> HistoryDiagnostics {
        let mut channels = self.channels.lock().await;
        let mut idle = Vec::new();
        let mut report = HistoryDiagnostics::default();
        for (id, channel) in channels.iter() {
            if pinned(channel) {
                if let Some(protected) = protected.as_mut() {
                    protected.push(Arc::clone(channel));
                }
                continue;
            }
            // Without an open capability or another channel Arc, no operation owns
            // this state. Admission cannot hand it out until the map lock is released.
            let bytes = retained_bytes(channel).await;
            report.idle_channels += 1;
            report.idle_bytes = report.idle_bytes.saturating_add(bytes);
            if budget.is_some() {
                idle.push((channel.last_access.load(Ordering::Relaxed), *id, bytes));
            }
        }
        if let Some(budget) = budget
            && (report.idle_channels > budget.idle_channels
                || report.idle_bytes > budget.idle_bytes)
        {
            idle.sort_unstable_by_key(|(access, id, _)| (*access, *id));
            for (_, id, bytes) in idle {
                if report.idle_channels <= budget.idle_channels
                    && report.idle_bytes <= budget.idle_bytes
                {
                    break;
                }
                channels.remove(&id);
                report.idle_channels -= 1;
                report.idle_bytes = report.idle_bytes.saturating_sub(bytes);
                self.counters.evictions.fetch_add(1, Ordering::Relaxed);
            }
        }
        if protected.is_some() {
            report.work = self.counters.snapshot();
        }
        report
    }

    pub(super) async fn diagnostics(&self, budget: Option<HistoryBudget>) -> HistoryDiagnostics {
        let mut protected = Vec::new();
        let mut report = self.sweep(budget, Some(&mut protected)).await;
        // An admitted writer can hold the model while sealing its channel under the
        // map lock. Obtain its byte estimate after releasing that lock.
        report.pinned_channels = protected.len();
        for channel in protected {
            report.pinned_bytes = report
                .pinned_bytes
                .saturating_add(retained_bytes(&channel).await);
        }
        report
    }
}

fn pinned(channel: &Arc<Channel>) -> bool {
    Arc::strong_count(channel) > 1 || channel.is_open()
}

async fn retained_bytes(channel: &Channel) -> usize {
    let state = channel.state.lock().await;
    let publication = channel
        .publication
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    state
        .encoded_bytes
        .saturating_add(
            state
                .model
                .entries
                .len()
                .saturating_mul(size_of::<Entry>() + INDEX_ENTRY_OVERHEAD_BYTES),
        )
        .saturating_add(
            state
                .model
                .order
                .len()
                .saturating_mul(size_of::<MessageKey>() + INDEX_ENTRY_OVERHEAD_BYTES),
        )
        .saturating_add(
            state
                .model
                .chunks
                .len()
                .saturating_mul(CHUNK_METADATA_ESTIMATE_BYTES),
        )
        .saturating_add(
            state
                .model
                .deletions
                .values()
                .map(|ids| ids.len().saturating_mul(UUID_BYTES) + INDEX_ENTRY_OVERHEAD_BYTES)
                .sum::<usize>(),
        )
        .saturating_add(publication.payload_bytes)
}

impl Session {
    /// Inspect account-local resident history and cumulative work. Does not load cold channels.
    /// Counted bytes are deterministic estimates, not allocator/GPU/process memory measurements.
    /// # Errors
    /// Returns closed-session/client or executor failure.
    pub async fn history_diagnostics(&self) -> Result<HistoryDiagnostics, ClientError> {
        let session = self.clone();
        self.client
            .dispatch(async move {
                if session.is_closed() {
                    return Err(ClientError::Closed);
                }
                Ok(session.inner.history.diagnostics(None).await)
            })
            .await
    }

    /// Refresh unread state, then enforce configured idle-history limits without deleting disk data.
    /// The returned idle counts describe the eviction pass. A capability released afterwards
    /// becomes eligible on the next pass. Active handles, subscriptions and operations stay pinned.
    /// Maintenance also runs on history changes and once per second while the session is active.
    /// # Errors
    /// Returns closed/superseded session, read-state storage or executor failure.
    pub async fn trim_history(&self) -> Result<HistoryDiagnostics, ClientError> {
        let session = self.clone();
        self.client
            .dispatch(async move {
                crate::reading::reconcile::refresh_reading(&session).await?;
                Ok(session
                    .inner
                    .history
                    .diagnostics(Some(session.client.inner.config.history))
                    .await)
            })
            .await
    }
}

#[cfg(test)]
mod tests;
