//! Payload-free resource admission diagnostics; rejected authority is never treated as an empty list.

use crate::session::FfiSession;
use papo_sdk_ui::sdk;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiResourceGroup {
    Server,
    Channels,
    Roles,
    Members,
    Profiles,
    Directs,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAdmissionFault {
    MissingList,
    MissingField,
    InvalidId,
    DuplicateId,
    UnexpectedId,
    MissingOwnRow,
    Incomplete,
    ExceedsLimit,
    UnsupportedValue,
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
#[derive(Clone, uniffi::Record)]
pub struct FfiAdmissionIssue {
    pub group: FfiResourceGroup,
    pub fault: FfiAdmissionFault,
}
#[derive(Clone, uniffi::Record)]
pub struct FfiAdmissionDiagnostics {
    pub dropped_rows: u64,
    pub last_dropped: Option<FfiAdmissionIssue>,
    pub rejected_replacements: u64,
    pub last_rejection: Option<FfiAdmissionIssue>,
}
#[uniffi::export]
impl FfiSession {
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
