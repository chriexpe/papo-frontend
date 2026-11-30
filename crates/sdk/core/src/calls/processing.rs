//! The person's own audio processing for calls: echo cancellation and noise suppression on what
//! the microphone sends. A device setting the client stores and passes at join and on change; an
//! engine that can't run them ignores it, and the client leaves the switches out.

/// Which processing runs on the microphone's sound before it is sent. Both are on by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioProcessing {
    /// Removes the call's own sound, played by the speaker, from what the microphone picks up.
    pub echo_cancellation: bool,
    /// Reduces steady background noise.
    pub noise_suppression: bool,
}

impl Default for AudioProcessing {
    fn default() -> Self {
        Self {
            echo_cancellation: true,
            noise_suppression: true,
        }
    }
}

impl AudioProcessing {
    /// No processing at all: what the microphone picks up is sent as it is.
    pub const OFF: Self = Self {
        echo_cancellation: false,
        noise_suppression: false,
    };
}
