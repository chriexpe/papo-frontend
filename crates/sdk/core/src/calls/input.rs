//! How the person's microphone sends while it is on (`docs/design.md` §17.9, Input mode): voice
//! activity, where sound under the sensitivity mark isn't sent, or push to talk, where nothing
//! is sent unless the key is held or its release delay runs. A device setting the client stores
//! and passes at join and on change.
//!
//! Owns the settings, the gate the engine applies ([`MicGate`], [`Sends`]) and what clients are shown
//! ([`MicTransmission`]). The gate never opens or closes the device: turning the microphone off
//! does (`local_audio.rs`), and always wins. Holding push to talk is `push_to_talk.rs`'s; how
//! the attempt turns both into the engine's gate is `mic_gate.rs`'s.

/// Longest push-to-talk release delay, in milliseconds.
pub const MAX_RELEASE_DELAY_MS: u16 = 1000;

/// The sensitivity mark's range, in dBov: from this (the quietest sound a microphone gives) up
/// to `0`, the overload point.
pub const MIN_SENSITIVITY_DBOV: i8 = -80;

/// How the microphone's sound is let through while the microphone is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InputMode {
    /// Sent whenever the microphone is on: only speech (automatic sensitivity), or only sound
    /// above a manual sensitivity.
    #[default]
    VoiceActivity,
    /// Sent only while the push-to-talk key is held, and for the release delay after.
    PushToTalk,
}

/// The person's input mode and its settings. Both modes' settings are kept, so switching mode
/// keeps what was set for the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputSettings {
    /// Voice activity or push to talk.
    pub mode: InputMode,
    /// Voice activity: whether the engine's speech detector decides what is sent. An engine
    /// without one sends everything.
    pub automatic_sensitivity: bool,
    /// Voice activity with automatic sensitivity off: sound quieter than this, in dBov
    /// (`MIN_SENSITIVITY_DBOV..=0`), is not sent.
    pub sensitivity_dbov: i8,
    /// Push to talk: how long the microphone keeps sending after the key is let go, in
    /// milliseconds (`0..=MAX_RELEASE_DELAY_MS`).
    pub release_delay_ms: u16,
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            mode: InputMode::VoiceActivity,
            automatic_sensitivity: true,
            sensitivity_dbov: -52,
            release_delay_ms: 200,
        }
    }
}

impl InputSettings {
    /// The same settings with each value brought into its range.
    #[must_use]
    pub fn clamped(self) -> Self {
        Self {
            sensitivity_dbov: self.sensitivity_dbov.clamp(MIN_SENSITIVITY_DBOV, 0),
            release_delay_ms: self.release_delay_ms.min(MAX_RELEASE_DELAY_MS),
            ..self
        }
    }

    /// What of the open microphone these settings send: push to talk everything (the key is
    /// its gate), voice activity speech or sound above the mark.
    #[must_use]
    pub const fn sends(self) -> Sends {
        match self.mode {
            InputMode::VoiceActivity if self.automatic_sensitivity => Sends::Speech,
            InputMode::VoiceActivity => Sends::LouderThan {
                dbov: self.sensitivity_dbov,
            },
            _ => Sends::Everything,
        }
    }
}

/// What of an open gate's sound is sent. Whatever is held back goes as silence; after speech
/// or sound above the mark the engine keeps sending briefly, so words aren't cut between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Sends {
    /// Everything the microphone picks up.
    Everything,
    /// What the engine's speech detector takes for speech; an engine without a detector sends
    /// everything.
    Speech,
    /// Sound at least this loud, in dBov, measured after the input volume.
    LouderThan {
        /// The mark, `MIN_SENSITIVITY_DBOV..=0`.
        dbov: i8,
    },
}

/// What the engine lets through from an open microphone to what it sends. A closed gate sends
/// silence in the microphone's place, so the stream and its timing go on, and its RFC 6464
/// level says silence. The device stays open either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MicGate {
    /// Whether the microphone's sound may be sent at all (push to talk held, or voice activity).
    pub open: bool,
    /// While open, what of it is sent.
    pub sends: Sends,
}

impl MicGate {
    /// Everything the microphone picks up is sent: how a call sends without push to talk or a
    /// sensitivity.
    pub const OPEN: Self = Self {
        open: true,
        sends: Sends::Everything,
    };
}

impl Default for MicGate {
    fn default() -> Self {
        Self::OPEN
    }
}

/// Whether what the microphone picks up is sent now, as clients show it. Whether the device is
/// open is `CallSnapshot::mic_capture`'s: in push to talk it is open while nothing is sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MicTransmission {
    /// Nothing is sent: the microphone is off (or the sound), or it isn't capturing.
    #[default]
    Off,
    /// Push to talk: the microphone is open and nothing is sent until the key is held.
    Waiting,
    /// The microphone is sent: always in voice activity (sound under a manual sensitivity as
    /// silence), and in push to talk while the key is held or its release delay runs.
    Sending,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_activity_sends_speech_or_sound_above_the_mark_and_push_to_talk_everything() {
        let settings = InputSettings::default();
        assert_eq!(settings.sends(), Sends::Speech);
        let manual = InputSettings {
            automatic_sensitivity: false,
            ..settings
        };
        assert_eq!(manual.sends(), Sends::LouderThan { dbov: -52 });
        let push = InputSettings {
            mode: InputMode::PushToTalk,
            ..manual
        };
        assert_eq!(push.sends(), Sends::Everything);
    }

    #[test]
    fn values_out_of_range_are_brought_into_it() {
        let wild = InputSettings {
            sensitivity_dbov: -120,
            release_delay_ms: 5000,
            ..InputSettings::default()
        }
        .clamped();
        assert_eq!(wild.sensitivity_dbov, MIN_SENSITIVITY_DBOV);
        assert_eq!(wild.release_delay_ms, MAX_RELEASE_DELAY_MS);
        let loud = InputSettings {
            sensitivity_dbov: 10,
            ..InputSettings::default()
        };
        assert_eq!(loud.clamped().sensitivity_dbov, 0);
    }
}
