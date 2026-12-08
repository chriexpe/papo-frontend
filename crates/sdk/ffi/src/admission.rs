//! Payload-free resource admission diagnostics; rejected authority is never treated as an empty list.

use crate::session::FfiSession;
use papo_sdk_ui::sdk;

/// Authoritative resource group whose wire data was checked by the SDK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiResourceGroup {
    /// Server identity and metadata, excluding image bytes.
    Server,
    /// Channels and their permission overwrites.
    Channels,
    /// Role definitions and grants.
    Roles,
    /// Membership summaries, including the account's own role assignments.
    Members,
    /// On-demand user profiles without live presence or image bytes.
    Profiles,
    /// Direct-conversation identities and peer summaries.
    Directs,
    /// Blocked-user identities and summaries.
    Blocks,
}
impl From<sdk::CacheResource> for FfiResourceGroup {
    fn from(value: sdk::CacheResource) -> Self {
        match value {
            sdk::CacheResource::Server => Self::Server,
            sdk::CacheResource::Channels => Self::Channels,
            sdk::CacheResource::Roles => Self::Roles,
            sdk::CacheResource::Members => Self::Members,
            sdk::CacheResource::Profiles => Self::Profiles,
            sdk::CacheResource::Dms => Self::Directs,
            sdk::CacheResource::Blocks => Self::Blocks,
        }
    }
}
/// Payload-free reason a response or display row could not be admitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAdmissionFault {
    /// A required list or completion flag was absent or null.
    MissingList,
    /// A required security-bearing field was absent or null.
    MissingField,
    /// An identity did not satisfy the SDK's wire UUID contract.
    InvalidId,
    /// Multiple entries claimed the same identity.
    DuplicateId,
    /// A targeted response returned an identity that was not requested.
    UnexpectedId,
    /// A supposedly complete roster omitted the signed-in account's own row.
    MissingOwnRow,
    /// Pagination failed to establish completeness, for example through a stationary cursor.
    Incomplete,
    /// The list exceeded the pinned backend's supported maximum.
    ExceedsLimit,
    /// A wire value was outside the pinned backend contract and cannot imply ordinary access.
    UnsupportedValue,
    /// A newer SDK rejection category that this binding does not interpret.
    Unsupported,
}
impl From<sdk::AdmissionFault> for FfiAdmissionFault {
    fn from(value: sdk::AdmissionFault) -> Self {
        match value {
            sdk::AdmissionFault::MissingList => Self::MissingList,
            sdk::AdmissionFault::MissingField => Self::MissingField,
            sdk::AdmissionFault::InvalidId => Self::InvalidId,
            sdk::AdmissionFault::DuplicateId => Self::DuplicateId,
            sdk::AdmissionFault::UnexpectedId => Self::UnexpectedId,
            sdk::AdmissionFault::MissingOwnRow => Self::MissingOwnRow,
            sdk::AdmissionFault::Incomplete => Self::Incomplete,
            sdk::AdmissionFault::ExceedsLimit => Self::ExceedsLimit,
            sdk::AdmissionFault::UnsupportedValue => Self::UnsupportedValue,
            _ => Self::Unsupported,
        }
    }
}
/// A rejected replacement or dropped display row, without identifiers or server text.
#[derive(Clone, uniffi::Record)]
pub struct FfiAdmissionIssue {
    /// Resource group affected by this admission decision.
    pub group: FfiResourceGroup,
    /// Reason the SDK refused the data.
    pub fault: FfiAdmissionFault,
}
/// Session-scoped diagnostics; rejected replacements preserve the last admitted resource image.
#[derive(Clone, uniffi::Record)]
pub struct FfiAdmissionDiagnostics {
    /// Number of display-only rows or entries omitted from otherwise admitted replacements.
    pub dropped_rows: u64,
    /// Most recent display-only omission, or none before the first omission.
    pub last_dropped: Option<FfiAdmissionIssue>,
    /// Number of authoritative resource replacements rejected as a whole.
    pub rejected_replacements: u64,
    /// Most recent whole-group rejection, or none before the first rejection.
    pub last_rejection: Option<FfiAdmissionIssue>,
}
#[uniffi::export]
impl FfiSession {
    /// Reads this exact session's counters without fetching data or changing access authority.
    #[must_use]
    pub fn admission_diagnostics(&self) -> FfiAdmissionDiagnostics {
        let value = self.inner.resource_admission();
        FfiAdmissionDiagnostics {
            dropped_rows: value.dropped_rows,
            rejected_replacements: value.rejected_replacements,
            last_dropped: value.last_dropped.map(|issue| FfiAdmissionIssue {
                group: issue.group.into(),
                fault: issue.fault.into(),
            }),
            last_rejection: value.last_rejection.map(|issue| FfiAdmissionIssue {
                group: issue.group.into(),
                fault: issue.fault.into(),
            }),
        }
    }
}
