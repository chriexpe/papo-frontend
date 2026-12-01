//! What a stage says when a Join didn't hold (`docs/design.md` §17.2, §17.3): the SDK's
//! retained ending of the client's last call, or its refusal of a Join before any call started.
//!
//! Owns only the reading of the SDK's reasons. Endings the design doesn't cover yet (removed by
//! the server, the room closed, the connection lost, the account gone) say nothing here until
//! they are decided (A3.2); the call's own ending is never rebuilt from UI events.

use papo_sdk::{CallEndReason, CallError};

/// What went wrong with joining, as the stage says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setback {
    /// The account may not join this call: "You can't join this call."
    CantJoin,
    /// The call is at its cap: "This call is full."
    Full,
    /// Joining failed on the way: "Couldn't connect" (§17.11).
    Failed,
}

impl Setback {
    /// The setback a call that ended for `reason` leaves, if the design says one.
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
            // Nothing to say after leaving on purpose, moving to another call, or the app or
            // account going (LocalLeave, Switched, HostTerminated, LoggedOut, Shutdown). Not
            // designed yet, so nothing either until A3.2 decides: removed by the server, the
            // room closed, permission uncertain, the connection lost, the account removed.
            _ => None,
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
}
