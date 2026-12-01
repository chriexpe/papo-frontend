//! What the desktop says when a call didn't hold (`docs/design.md` §17.2, §17.3): the SDK's
//! retained ending of the client's last call, or its refusal of a Join before any call started,
//! read into what the stage and the call pill say and which retry they offer.
//!
//! Owns only the reading of the SDK's reasons, by reason alone: the call's own ending is never
//! rebuilt from UI events. Whether a retry is offered at all is the caller's, from the live
//! voice access (a retry shows exactly where Join would).

use papo_sdk::{CallEndReason, CallError};

/// What went wrong with a call, as the stage and the pill say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setback {
    /// The account may not join this call: "You can't join this call."
    CantJoin,
    /// The call is at its cap: "This call is full."
    Full,
    /// Joining failed on the way: "Couldn't connect" (§17.11).
    Failed,
    /// The connection to the server went while in the call.
    Lost,
    /// The server removed you from the call.
    Removed,
    /// What the account may do here became uncertain, so the call ended.
    AccessChanged,
    /// The room was closed or its channel deleted.
    Closed,
    /// The call ended for a reason this build doesn't know: "The call ended unexpectedly".
    Unexpected,
}

/// How a call's ending reads on the call pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    /// You left it: "You left {channel}" with Rejoin, until you move on (§17.3).
    Left,
    /// It didn't hold: the setback's line, its retry and ✕.
    Setback(Setback),
}

/// The press that joins again after an ending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Retry {
    /// After a Join that didn't get in: "Try again".
    TryAgain,
    /// After a call you were in: "Rejoin".
    Rejoin,
}

impl Setback {
    /// The setback a call that ended for `reason` leaves, if it says one.
    pub(crate) fn of_ending(reason: CallEndReason) -> Option<Setback> {
        match reason {
            CallEndReason::Forbidden => Some(Setback::CantJoin),
            CallEndReason::RoomFull => Some(Setback::Full),
            CallEndReason::JoinTimeout
            | CallEndReason::IceFetchFailed
            | CallEndReason::DeviceUnavailable
            | CallEndReason::NegotiationFailed
            | CallEndReason::InvalidSdp
            | CallEndReason::CodecUnsupported
            | CallEndReason::RateLimited
            | CallEndReason::AlreadyInRoom
            | CallEndReason::CommandOverflow
            | CallEndReason::MediaCommandFailed(_)
            | CallEndReason::ReleasePending => Some(Setback::Failed),
            CallEndReason::ConnectionLost => Some(Setback::Lost),
            CallEndReason::ServerRemoved => Some(Setback::Removed),
            CallEndReason::PermissionUnknown => Some(Setback::AccessChanged),
            CallEndReason::RoomClosed => Some(Setback::Closed),
            // Nothing to say after leaving on purpose, moving to another call, or the host, the
            // app or the account going.
            CallEndReason::LocalLeave
            | CallEndReason::Switched
            | CallEndReason::HostTerminated
            | CallEndReason::LoggedOut
            | CallEndReason::AccountRemoved
            | CallEndReason::Shutdown => None,
            // A reason this build doesn't know is a failure all the same: said, never dropped.
            _ => Some(Setback::Unexpected),
        }
    }

    /// The setback a Join the SDK refused before starting a call leaves, if any.
    pub(crate) fn of_refusal(error: CallError) -> Option<Setback> {
        match error {
            CallError::Forbidden => Some(Setback::CantJoin),
            // The app is closing: nothing to say.
            CallError::Closed => None,
            _ => Some(Setback::Failed),
        }
    }

    /// Something failed, rather than being refused or ended by someone: said in `danger`.
    pub(crate) fn failed(self) -> bool {
        matches!(self, Setback::Failed | Setback::Lost | Setback::Unexpected)
    }

    /// The retry this setback offers where joining is allowed: none where trying again can't
    /// help (refused, removed, closed).
    pub(crate) fn retry(self) -> Option<Retry> {
        match self {
            Setback::Failed | Setback::Full => Some(Retry::TryAgain),
            Setback::Lost | Setback::AccessChanged | Setback::Unexpected => Some(Retry::Rejoin),
            Setback::CantJoin | Setback::Removed | Setback::Closed => None,
        }
    }
}

impl Ending {
    /// How a call that ended for `reason` reads on the pill, if it says anything.
    pub(crate) fn of(reason: CallEndReason) -> Option<Ending> {
        match reason {
            CallEndReason::LocalLeave => Some(Ending::Left),
            reason => Setback::of_ending(reason).map(Ending::Setback),
        }
    }

    /// The retry it offers where joining is allowed.
    pub(crate) fn retry(self) -> Option<Retry> {
        match self {
            Ending::Left => Some(Retry::Rejoin),
            Ending::Setback(setback) => setback.retry(),
        }
    }
}
