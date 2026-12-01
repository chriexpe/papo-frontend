//! What the call's media engine says about how it sends: whether it fits what it sends to the
//! network, and whether the published camera is being sent now. Both are the engine's reports,
//! shown on the call's snapshot; the policy behind them is the engine's.

/// Whether the call fits what it sends to the network's measured capacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SendAdaptation {
    /// The capacity is estimated from the server's feedback; voice keeps its share and video
    /// follows what is left.
    Active,
    /// Fixed rates: this device has no estimator, or the server didn't agree to feedback.
    Unavailable,
}

/// Whether the published camera is being sent now. It says nothing about the person's choice:
/// a camera turned off has no transmission at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CameraTransmission {
    /// Sent, but the server hasn't said yet that it receives it: nobody else sees it until it
    /// does. A publication the server never confirms fails the camera
    /// (`CallWarning::CameraUnavailable`) rather than stay on with nobody receiving it.
    Starting,
    /// Sent and received by the server, at whatever quality the connection carries.
    Sending,
    /// The connection can't carry even the camera's lowest quality: nothing is sent until it
    /// can, and the camera stays on.
    SuspendedForBandwidth,
}
