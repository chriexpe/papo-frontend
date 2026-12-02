//! What the SDK and a media engine say to each other about sharing a screen: the host's source,
//! how a share ended, and whether it is being sent now. Sharing (the request, its fences, what the
//! server hears) is `screen.rs`'s; capturing and sending, the engine's; asking the person which
//! screen, the host's.

use std::any::Any;

/// A screen (or window) the person chose to share, as the host opened it: a platform capture
/// session the SDK carries to the media engine without knowing it.
///
/// Releasing it (closing the capture session) is the host object's `Drop`: the SDK and the
/// engine each hold it while they use it, so it is released once, when both have let go. The SDK
/// lets go when the share stops, ends, fails or is replaced, and when its call ends, outside its
/// state lock. `Drop` must not block, and must not call back into the SDK: it can run on the
/// engine's thread, or with a command still queued for the engine when the call ends; a host that
/// closes its session with a round trip schedules that elsewhere.
pub trait ScreenSource: Send + Sync + 'static {
    /// Downcast hook for the injected media implementation.
    fn as_any(&self) -> &(dyn Any + Send + Sync);
}

/// Why the engine stopped a share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScreenShareEnd {
    /// The source ended: the person stopped it outside the call (the system's own control), the
    /// shared window closed, or the system revoked it. Not a failure.
    Ended,
    /// It could not be sent: no encoder, a broken source, or the server never received it.
    Failed,
}

/// Whether a share is being sent now. A share that isn't asked for has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScreenTransmission {
    /// Asked for, but the server hasn't said yet that it receives it: nobody else sees it until
    /// it does. A share the server never confirms ends as [`ScreenShareEnd::Failed`].
    Starting,
    /// Sent and received by the server.
    Sending,
    /// The connection can't carry even its lowest frame rate: nothing is sent until it can, and
    /// the share stays on.
    SuspendedForBandwidth,
}
