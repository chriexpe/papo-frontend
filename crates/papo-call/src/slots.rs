//! Receive capacity requested in the first offer. The SDK owns subscription demand and the SFU
//! owns slot assignment. Track identity is read from negotiated SDP and the SDK's route snapshots.

/// Number of receive-only transceivers provisioned for each media kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiveSlots {
    /// Maximum simultaneous camera and screen streams requested together.
    pub video: u8,
    /// Maximum simultaneous microphone streams requested.
    pub audio: u8,
    /// Maximum simultaneous screen-share sound streams requested, offered after the microphone
    /// lines: the SFU gives its first audio lines to microphones and the next ones to shares'
    /// sound (the backend's `VOICE_AUDIO_SLOTS` + `VOICE_SCREEN_AUDIO_SLOTS`). The SDK asks
    /// for at most this many shares at once.
    pub screen_audio: u8,
}

impl Default for ReceiveSlots {
    fn default() -> Self {
        Self {
            video: 6,
            audio: 8,
            screen_audio: u8::try_from(papo_sdk::SCREEN_AUDIO_SLOTS).unwrap_or(u8::MAX),
        }
    }
}

impl ReceiveSlots {
    /// Bounds negotiation and leaves room for microphone and camera publication.
    pub(crate) fn is_supported(self) -> bool {
        u16::from(self.video) + u16::from(self.audio) + u16::from(self.screen_audio) <= 62
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_screen_audio_slots_matches_sdk_planner_limit() {
        assert_eq!(
            usize::from(ReceiveSlots::default().screen_audio),
            papo_sdk::SCREEN_AUDIO_SLOTS
        );
    }
}
