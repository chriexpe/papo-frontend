//! The person's own audio processing for calls: echo cancellation and noise suppression on what
//! the microphone sends. A device setting the client stores and passes at join and on change; an
//! engine that can't run them ignores it, and the client leaves the switches out.

/// How aggressively noise suppression reduces background noise (WebRTC's four presets).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NoiseSuppressionLevel {
    /// Light suppression, preserving speech most faithfully.
    #[default]
    Low,
    /// Balanced suppression.
    Moderate,
    /// Stronger suppression.
    High,
    /// Strongest suppression, at the cost of more speech distortion.
    VeryHigh,
}

impl NoiseSuppressionLevel {
    /// All four levels, in ascending order.
    pub const ALL: [Self; 4] = [Self::Low, Self::Moderate, Self::High, Self::VeryHigh];
}

/// Which processing runs on the microphone's sound before it is sent. Both are on by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioProcessing {
    /// Removes the call's own sound, played by the speaker, from what the microphone picks up.
    pub echo_cancellation: bool,
    /// Reduces steady background noise.
    pub noise_suppression: bool,
    /// How aggressively noise suppression runs when enabled.
    pub noise_suppression_level: NoiseSuppressionLevel,
}

impl Default for AudioProcessing {
    fn default() -> Self {
        Self {
            echo_cancellation: true,
            noise_suppression: true,
            noise_suppression_level: NoiseSuppressionLevel::Low,
        }
    }
}

impl AudioProcessing {
    /// No processing at all: what the microphone picks up is sent as it is.
    pub const OFF: Self = Self {
        echo_cancellation: false,
        noise_suppression: false,
        noise_suppression_level: NoiseSuppressionLevel::Low,
    };
}
