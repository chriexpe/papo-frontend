//! Public non-secret remote-cleanup evidence. Local removal progress is a separate journal step.

/// Evidence about this removal's tracked push registration, not provider delivery or global erasure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
#[non_exhaustive]
pub enum PushCleanupStatus {
    /// This SDK has no active durable tracked registration for the account. This does not establish
    /// remote absence for registrations made by an older SDK or another client.
    NoTrackedRegistration = 0,
    /// Cleanup awaits its original answer, was not dispatched, or was definitely refused.
    /// A settled refusal needs explicit action; a surviving dispatch becomes Unknown on restart.
    Pending = 1,
    /// An admitted remote write may have completed. Neither restart nor generic retry replays it.
    Unknown = 2,
    /// The original tracked cleanup was acknowledged as removed or owner-scoped absent.
    Removed = 3,
    /// The user explicitly gave up remote recovery; local cleanup does not claim remote erasure.
    LocallyForgotten = 4,
}

/// Persisted sanitized cause of a pending cleanup; credentials and backend messages are excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PushCleanupFailure {
    /// No origin mutation bytes were sent.
    NotDispatched,
    /// A live authenticated cleanup capability could not be established.
    Authentication,
    /// The exact tracked token or protected credential could not be read safely.
    Credential,
    /// The backend definitely rejected the attempt with this HTTP status.
    Rejected {
        /// Actual HTTP status of the definite refusal; backend message text is excluded.
        status: u16,
    },
    /// Transport, cancellation or deadline did not establish an answer.
    Unavailable,
    /// Protected recovery information did not match the original registration.
    InvalidRecovery,
}

/// Whether the job removes private durable data or keeps the saved signed-out account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
#[non_exhaustive]
pub enum RemovalMode {
    /// Permanent account/server removal, including private local jobs, caches and media references.
    Permanent = 0,
    /// Sign out and remove the credential; keep the existing saved-account/cache policy.
    SignOut = 1,
}

impl PushCleanupStatus {
    pub(crate) fn permits_local_finalization(self) -> bool {
        matches!(
            self,
            Self::NoTrackedRegistration | Self::Removed | Self::LocallyForgotten
        )
    }

    pub(crate) fn decode(value: i64) -> rusqlite::Result<Self> {
        match value {
            0 => Ok(Self::NoTrackedRegistration),
            1 => Ok(Self::Pending),
            2 => Ok(Self::Unknown),
            3 => Ok(Self::Removed),
            4 => Ok(Self::LocallyForgotten),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    }
}

impl PushCleanupFailure {
    pub(crate) fn encode(self) -> (i64, Option<u16>) {
        match self {
            Self::NotDispatched => (1, None),
            Self::Authentication => (2, None),
            Self::Credential => (3, None),
            Self::Rejected { status } => (4, Some(status)),
            Self::Unavailable => (5, None),
            Self::InvalidRecovery => (6, None),
        }
    }

    pub(crate) fn decode(value: i64, status: Option<u16>) -> rusqlite::Result<Self> {
        match value {
            1 => Ok(Self::NotDispatched),
            2 => Ok(Self::Authentication),
            3 => Ok(Self::Credential),
            4 => status
                .map(|status| Self::Rejected { status })
                .ok_or(rusqlite::Error::InvalidQuery),
            5 => Ok(Self::Unavailable),
            6 => Ok(Self::InvalidRecovery),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    }
}
