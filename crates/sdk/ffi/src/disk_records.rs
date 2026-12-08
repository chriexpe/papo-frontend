//! Typed measurements from the shared SDK; estimates and physical allocation remain distinct.

use papo_sdk_ui::sdk;

/// Profile-wide physical accounting with separate ordinary and protected outgoing pressure.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiDiskReport {
    /// Configured ceiling for ordinary allocation.
    pub budget_bytes: u64,
    /// Physical allocation for databases, sidecars and encoded files, counted once.
    pub allocated_bytes: u64,
    /// Physical allocation charged to ordinary media/history pressure. Excludes all outgoing files.
    pub ordinary_bytes: u64,
    /// Database files plus exact WAL/SHM/journal sidecars, including state.sqlite.
    pub database_bytes: u64,
    /// Shared encoded media files, including staging/orphans.
    pub media_bytes: u64,
    /// All physical outgoing allocation, including temporary copies and export scratch.
    pub outgoing_bytes: u64,
    /// Physical bytes of the outgoing bucket used by in-progress copies, oversized originals
    /// and export work directories. Included in both `outgoing_bytes` and `allocated_bytes`.
    pub staging_bytes: u64,
    /// Configured profile-wide allowance for the complete outgoing bucket.
    pub staging_budget_bytes: u64,
    /// Protected profile lock and filesystem-security migration marker allocation.
    pub profile_bytes: u64,
    /// Actual allocation difference after maintenance, saturating at zero.
    pub reclaimed_bytes: u64,
    /// Number of LRU content files evicted.
    pub media_evictions: u64,
    /// Number of bounded history-prefix eviction transactions.
    pub history_turns: u64,
    /// Largest requested history-row mutation count, including metadata, in a committed retention turn.
    pub max_history_rows_per_turn: u64,
    /// True if a reader blocked a truncating checkpoint during this maintenance burst.
    pub reclaim_blocked: bool,
    /// True when ordinary allocation remains above its configured ceiling.
    pub pressure: bool,
}
impl From<sdk::DiskReport> for FfiDiskReport {
    fn from(value: sdk::DiskReport) -> Self {
        Self {
            budget_bytes: value.budget_bytes,
            allocated_bytes: value.allocated_bytes,
            ordinary_bytes: value.ordinary_bytes,
            database_bytes: value.database_bytes,
            media_bytes: value.media_bytes,
            outgoing_bytes: value.outgoing_bytes,
            staging_bytes: value.staging_bytes,
            staging_budget_bytes: value.staging_budget_bytes,
            profile_bytes: value.profile_bytes,
            reclaimed_bytes: value.reclaimed_bytes,
            media_evictions: value.media_evictions,
            history_turns: value.history_turns,
            max_history_rows_per_turn: value.max_history_rows_per_turn as u64,
            reclaim_blocked: value.reclaim_blocked,
            pressure: value.pressure,
        }
    }
}
