//! Typed call refusals and endings; an ended attempt is never retargeted to its replacement.

use papo_sdk_ui::sdk;

/// Foreign representation of the SDK `CallError` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Error, thiserror::Error)]
pub enum FfiCallError {
    /// Malformed foreign identity or unsupported settings.
    #[error("invalid call input")]
    InvalidInput,
    /// Another account holds the call.
    #[error("Another account holds the call")]
    Busy,
    /// Session offline.
    #[error("Session offline")]
    Offline,
    /// Voice access denied.
    #[error("Voice access denied")]
    Forbidden,
    /// Voice access unknown.
    #[error("Voice access unknown")]
    PermissionUnknown,
    /// Target is not a voice channel.
    #[error("Target is not a voice channel")]
    NotVoiceChannel,
    /// No native media factory configured.
    #[error("No native media factory configured")]
    MediaUnavailable,
    /// Prior native media has not drained.
    #[error("Prior native media has not drained")]
    ReleasePending,
    /// This call attempt ended.
    #[error("This call attempt ended")]
    Ended,
    /// Account session unavailable.
    #[error("Account session unavailable")]
    AccountNotFound,
    /// Session or native destination capability closed.
    #[error("call capability closed")]
    Closed,
    /// A newer SDK state this binding does not understand.
    #[error("unrecognized SDK state")]
    Unrecognized,
}

impl From<sdk::CallError> for FfiCallError {
    fn from(value: sdk::CallError) -> Self {
        match value {
            sdk::CallError::Busy => Self::Busy,
            sdk::CallError::Offline => Self::Offline,
            sdk::CallError::Forbidden => Self::Forbidden,
            sdk::CallError::PermissionUnknown => Self::PermissionUnknown,
            sdk::CallError::NotVoiceChannel => Self::NotVoiceChannel,
            sdk::CallError::MediaUnavailable => Self::MediaUnavailable,
            sdk::CallError::ReleasePending => Self::ReleasePending,
            sdk::CallError::Ended => Self::Ended,
            sdk::CallError::AccountNotFound => Self::AccountNotFound,
            sdk::CallError::Closed => Self::Closed,
            _ => Self::Unrecognized,
        }
    }
}

/// Foreign representation of the SDK `MediaLeaseError` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMediaLeaseError {
    /// Media lease stopped.
    Closed,
    /// Media command queue is full.
    Full,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::MediaLeaseError> for FfiMediaLeaseError {
    fn from(value: sdk::MediaLeaseError) -> Self {
        match value {
            sdk::MediaLeaseError::Closed => Self::Closed,
            sdk::MediaLeaseError::Full => Self::Full,
            _ => Self::Unrecognized,
        }
    }
}

/// Terminal reason retained for the exact account and attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCallEndReason {
    /// SDK `LocalLeave` ending.
    LocalLeave,
    /// SDK `Switched` ending.
    Switched,
    /// SDK `HostTerminated` ending.
    HostTerminated,
    /// SDK `ServerRemoved` ending.
    ServerRemoved,
    /// SDK `RoomClosed` ending.
    RoomClosed,
    /// SDK `Forbidden` ending.
    Forbidden,
    /// SDK `PermissionUnknown` ending.
    PermissionUnknown,
    /// SDK `RoomFull` ending.
    RoomFull,
    /// SDK `AlreadyInRoom` ending.
    AlreadyInRoom,
    /// SDK `RateLimited` ending.
    RateLimited,
    /// SDK `InvalidSdp` ending.
    InvalidSdp,
    /// SDK `CodecUnsupported` ending.
    CodecUnsupported,
    /// SDK `JoinTimeout` ending.
    JoinTimeout,
    /// SDK `IceFetchFailed` ending.
    IceFetchFailed,
    /// SDK `DeviceUnavailable` ending.
    DeviceUnavailable,
    /// SDK `NegotiationFailed` ending.
    NegotiationFailed,
    /// SDK `CommandOverflow` ending.
    CommandOverflow,
    /// SDK `ReleasePending` ending.
    ReleasePending,
    /// SDK `ConnectionLost` ending.
    ConnectionLost,
    /// SDK `LoggedOut` ending.
    LoggedOut,
    /// SDK `AccountRemoved` ending.
    AccountRemoved,
    /// SDK `Shutdown` ending.
    Shutdown,
    /// Required media command was rejected.
    MediaCommandFailed {
        /// Native command failure.
        failure: FfiMediaLeaseError,
    },
    /// New SDK ending not recognized by this binding.
    Unrecognized,
}

impl From<sdk::CallEndReason> for FfiCallEndReason {
    fn from(value: sdk::CallEndReason) -> Self {
        match value {
            sdk::CallEndReason::LocalLeave => Self::LocalLeave,
            sdk::CallEndReason::Switched => Self::Switched,
            sdk::CallEndReason::HostTerminated => Self::HostTerminated,
            sdk::CallEndReason::ServerRemoved => Self::ServerRemoved,
            sdk::CallEndReason::RoomClosed => Self::RoomClosed,
            sdk::CallEndReason::Forbidden => Self::Forbidden,
            sdk::CallEndReason::PermissionUnknown => Self::PermissionUnknown,
            sdk::CallEndReason::RoomFull => Self::RoomFull,
            sdk::CallEndReason::AlreadyInRoom => Self::AlreadyInRoom,
            sdk::CallEndReason::RateLimited => Self::RateLimited,
            sdk::CallEndReason::InvalidSdp => Self::InvalidSdp,
            sdk::CallEndReason::CodecUnsupported => Self::CodecUnsupported,
            sdk::CallEndReason::JoinTimeout => Self::JoinTimeout,
            sdk::CallEndReason::IceFetchFailed => Self::IceFetchFailed,
            sdk::CallEndReason::DeviceUnavailable => Self::DeviceUnavailable,
            sdk::CallEndReason::NegotiationFailed => Self::NegotiationFailed,
            sdk::CallEndReason::CommandOverflow => Self::CommandOverflow,
            sdk::CallEndReason::ReleasePending => Self::ReleasePending,
            sdk::CallEndReason::ConnectionLost => Self::ConnectionLost,
            sdk::CallEndReason::LoggedOut => Self::LoggedOut,
            sdk::CallEndReason::AccountRemoved => Self::AccountRemoved,
            sdk::CallEndReason::Shutdown => Self::Shutdown,
            sdk::CallEndReason::MediaCommandFailed(failure) => Self::MediaCommandFailed {
                failure: failure.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}

/// Attempt lifecycle, with the end reason carried only in the terminal state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCallPhase {
    /// No active attempt.
    Idle,
    /// ICE lookup and native startup.
    Preparing,
    /// Membership request sent.
    Joining,
    /// Membership admitted, media negotiating.
    Joined,
    /// Media transport connected.
    Connected,
    /// This attempt ended; native drain may still be pending.
    Ended {
        /// Why the attempt ended.
        reason: FfiCallEndReason,
    },
    /// SDK phase not recognized by this binding.
    Unrecognized,
}
impl From<sdk::CallPhase> for FfiCallPhase {
    fn from(value: sdk::CallPhase) -> Self {
        match value {
            sdk::CallPhase::Idle => Self::Idle,
            sdk::CallPhase::Preparing => Self::Preparing,
            sdk::CallPhase::Joining => Self::Joining,
            sdk::CallPhase::Joined => Self::Joined,
            sdk::CallPhase::Connected => Self::Connected,
            sdk::CallPhase::Ended(reason) => Self::Ended {
                reason: reason.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
