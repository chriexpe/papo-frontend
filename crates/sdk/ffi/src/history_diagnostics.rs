//! Typed measurements from the shared SDK; estimates and physical allocation remain distinct.

use papo_sdk_ui::sdk;

use crate::{error::FfiError, session::FfiSession};

/// Cumulative SDK history work, independent of renderer work and physical file allocation.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiHistoryWork {
    /// Entries examined to build or update raw publications.
    pub publication_entries: u64,
    /// Message payloads encoded for publication equality checks.
    pub publication_encodes: u64,
    /// Accepted raw publication count.
    pub publications: u64,
    /// Rows submitted to successful cache write transactions.
    pub persisted_rows: u64,
    /// Encoded row and metadata bytes submitted to successful cache transactions.
    pub persisted_bytes: u64,
    /// Cache model hydration count.
    pub cache_loads: u64,
    /// Idle channel models evicted without touching disk history.
    pub evictions: u64,
    /// Latest generation whose initial open/unread channel overlap and mark lookup completed.
    pub catchup_generation: u64,
    /// Largest reconnect gateway journal observed.
    pub reconnect_journal_peak: u64,
    /// Reconnect generations refused because their gateway journal overflowed.
    pub reconnect_overflows: u64,
}
impl From<sdk::HistoryWork> for FfiHistoryWork {
    fn from(value: sdk::HistoryWork) -> Self {
        Self {
            publication_entries: value.publication_entries,
            publication_encodes: value.publication_encodes,
            publications: value.publications,
            persisted_rows: value.persisted_rows,
            persisted_bytes: value.persisted_bytes,
            cache_loads: value.cache_loads,
            evictions: value.evictions,
            catchup_generation: value.catchup_generation,
            reconnect_journal_peak: value.reconnect_journal_peak,
            reconnect_overflows: value.reconnect_overflows,
        }
    }
}

/// Current warm/pinned history memory estimates and the session's cumulative history work.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiHistoryDiagnostics {
    /// Models protected by a handle, watch receiver, or in-flight channel reference.
    pub pinned_channels: u64,
    /// Models eligible for the warm idle cache.
    pub idle_channels: u64,
    /// Estimated bytes owned by pinned histories.
    pub pinned_bytes: u64,
    /// Estimated bytes owned by idle histories.
    pub idle_bytes: u64,
    /// Cumulative work since this account session was created.
    pub work: FfiHistoryWork,
}
impl From<sdk::HistoryDiagnostics> for FfiHistoryDiagnostics {
    fn from(value: sdk::HistoryDiagnostics) -> Self {
        Self {
            pinned_channels: value.pinned_channels as u64,
            idle_channels: value.idle_channels as u64,
            pinned_bytes: value.pinned_bytes as u64,
            idle_bytes: value.idle_bytes as u64,
            work: value.work.into(),
        }
    }
}

#[uniffi::export]
impl FfiSession {
    /// Snapshot accounting without hydrating any cold history.
    /// # Errors
    /// Returns the original account's closed or SDK executor failure.
    pub async fn history_diagnostics(&self) -> Result<FfiHistoryDiagnostics, FfiError> {
        Ok(self.inner.history_diagnostics().await?.into())
    }
    /// Explicit memory-pressure maintenance; active capabilities remain protected by the SDK.
    /// # Errors
    /// Returns the original account's closed or SDK executor failure.
    pub async fn trim_history(&self) -> Result<FfiHistoryDiagnostics, FfiError> {
        Ok(self.inner.trim_history().await?.into())
    }
}
