//! Persistence evidence at shutdown; callback and native resource completion are never inferred from a deadline.

use papo_sdk_ui::sdk::{StorageShutdown, storage_worker as sdk};

/// Persistence evidence for a write that received no successful commit acknowledgment.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiWriteDisposition {
    /// The command was still queued when the drain deadline was reached.
    NotStarted,
    /// SQLite or a callback was running; a late physical commit remained possible.
    OutcomeUnknown,
    /// The transaction returned an error without acknowledgment.
    Failed,
    /// The SDK supplied a disposition this binding does not yet represent.
    Unsupported,
}

/// An admitted command whose persistence was not positively acknowledged.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiUnpersistedWrite {
    /// Worker-local registered database identifier.
    pub database_id: u64,
    /// Worker-local command identifier, scoped to the corresponding writer report.
    pub command_id: u64,
    /// Whether the deadline allowed the SDK to establish the physical outcome.
    pub disposition: FfiWriteDisposition,
}

/// One writer's drain evidence, separate from foreign callbacks and native resource lifetime.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiWriterShutdown {
    /// Whether its storage thread closed all connections and ended before the reported drain completed.
    pub finished: bool,
    /// Whether the configured drain deadline elapsed before the writer finished.
    pub deadline_reached: bool,
    /// Commands for which no successful commit acknowledgment was delivered.
    pub unpersisted: Vec<FfiUnpersistedWrite>,
    /// Isolated drain/checkpoint failures; no paths or SQL.
    pub failures: Vec<FfiDatabaseFailure>,
}

/// Database-local shutdown failure; other databases may still have drained successfully.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiDatabaseFailure {
    /// Worker-local registered database identifier.
    pub database_id: u64,
    /// Sanitized storage-worker failure.
    pub reason: crate::storage_errors::FfiWorkerFailure,
}

/// SDK storage shutdown evidence returned after the SDK's actual shutdown/join sequence.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiShutdownReport {
    /// Whether admitted reads drained within the configured shutdown interval.
    pub reads_drained: bool,
    /// Durable account/state writer evidence.
    pub state: FfiWriterShutdown,
    /// Shared-cache/media writer evidence.
    pub shared: FfiWriterShutdown,
}

impl From<sdk::ShutdownReport> for FfiWriterShutdown {
    fn from(value: sdk::ShutdownReport) -> Self {
        Self {
            finished: value.finished,
            deadline_reached: value.deadline_reached,
            unpersisted: value
                .unpersisted
                .into_iter()
                .map(|write| FfiUnpersistedWrite {
                    database_id: write.database_id,
                    command_id: write.command_id,
                    disposition: match write.disposition {
                        sdk::WriteDisposition::NotStarted => FfiWriteDisposition::NotStarted,
                        sdk::WriteDisposition::OutcomeUnknown => {
                            FfiWriteDisposition::OutcomeUnknown
                        }
                        sdk::WriteDisposition::Failed => FfiWriteDisposition::Failed,
                        _ => FfiWriteDisposition::Unsupported,
                    },
                })
                .collect(),
            failures: value
                .failures
                .into_iter()
                .map(|failure| FfiDatabaseFailure {
                    database_id: failure.database_id,
                    reason: (&failure.error).into(),
                })
                .collect(),
        }
    }
}

impl From<StorageShutdown> for FfiShutdownReport {
    fn from(value: StorageShutdown) -> Self {
        Self {
            reads_drained: value.reads_drained,
            state: value.state.into(),
            shared: value.shared.into(),
        }
    }
}
