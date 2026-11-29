//! The local microphone and sound as one state, with the sound-off rule: sound off turns the
//! microphone off too; turning sound back on restores the microphone as it was, and turning the
//! microphone on brings both back. Also the order of the media commands for a change. Sending
//! them, and the server's `voice_mute`, belongs to `controls.rs`.

use super::media_port::MediaCommand;

/// Whether you can be heard and whether you can hear the call.
///
/// The three states rule out sound off with a live microphone: you never talk while deaf to
/// the reply. Sound off is local; the server only learns that the microphone is muted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LocalAudio {
    /// Microphone on, sound on.
    Live,
    /// Microphone off, sound on. Calls start here unless the caller asks otherwise.
    #[default]
    MicOff,
    /// Sound off, so the microphone is off too.
    SoundOff {
        /// The microphone stays off when sound comes back.
        mic_was_off: bool,
    },
}

impl LocalAudio {
    /// Whether the microphone is muted (also while sound is off).
    #[must_use]
    pub const fn mic_muted(self) -> bool {
        !matches!(self, Self::Live)
    }

    /// Whether the call's sound is off.
    #[must_use]
    pub const fn sound_off(self) -> bool {
        matches!(self, Self::SoundOff { .. })
    }

    /// The state after turning the microphone on or off. Turning it on while sound is off
    /// brings sound back as well; turning it off then keeps it off when sound returns.
    #[must_use]
    pub const fn with_mic(self, on: bool) -> Self {
        match (self, on) {
            (_, true) => Self::Live,
            (Self::Live | Self::MicOff, false) => Self::MicOff,
            (Self::SoundOff { .. }, false) => Self::SoundOff { mic_was_off: true },
        }
    }

    /// The state after turning the sound on or off. Off remembers the microphone; on restores it.
    #[must_use]
    pub const fn with_sound(self, on: bool) -> Self {
        match (self, on) {
            (Self::Live, false) => Self::SoundOff { mic_was_off: false },
            (Self::MicOff, false) => Self::SoundOff { mic_was_off: true },
            (Self::SoundOff { mic_was_off: false }, true) => Self::Live,
            (Self::SoundOff { mic_was_off: true }, true) => Self::MicOff,
            (state, _) => state,
        }
    }
}

/// Media commands from (`was_muted`, `was_sound_off`) to `next`, ordered so the microphone is
/// never live while sound is off: muting goes microphone first, unmuting sound first.
/// `resend_mic` repeats an unchanged microphone.
pub(crate) fn media_commands(
    was_muted: bool,
    was_sound_off: bool,
    next: LocalAudio,
    resend_mic: bool,
) -> impl Iterator<Item = MediaCommand> {
    let mic = (resend_mic || was_muted != next.mic_muted()).then_some(MediaCommand::SetMuted {
        muted: next.mic_muted(),
    });
    let sound = (was_sound_off != next.sound_off()).then_some(MediaCommand::SetSoundOff {
        off: next.sound_off(),
    });
    let ordered = if next.mic_muted() {
        [mic, sound]
    } else {
        [sound, mic]
    };
    ordered.into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use super::{
        super::media_port::MediaCommand,
        LocalAudio::{self, Live, MicOff, SoundOff},
        media_commands,
    };

    fn labels(commands: impl Iterator<Item = MediaCommand>) -> Vec<&'static str> {
        commands
            .map(|command| match command {
                MediaCommand::SetMuted { muted: true } => "mic off",
                MediaCommand::SetMuted { muted: false } => "mic on",
                MediaCommand::SetSoundOff { off: true } => "sound off",
                MediaCommand::SetSoundOff { off: false } => "sound on",
                _ => "other",
            })
            .collect()
    }

    #[test]
    fn media_hears_the_microphone_go_first_and_come_back_last() {
        let off = SoundOff { mic_was_off: false };
        assert_eq!(
            labels(media_commands(false, false, off, false)),
            ["mic off", "sound off"]
        );
        assert_eq!(
            labels(media_commands(true, true, Live, false)),
            ["sound on", "mic on"]
        );
        assert_eq!(
            labels(media_commands(
                true,
                false,
                SoundOff { mic_was_off: true },
                false
            )),
            ["sound off"]
        );
        assert_eq!(
            labels(media_commands(true, false, MicOff, true)),
            ["mic off"]
        );
        assert!(media_commands(true, true, off, false).next().is_none());
    }

    #[test]
    fn sound_off_takes_the_microphone_and_gives_it_back_as_it_was() {
        assert_eq!(Live.with_sound(false), SoundOff { mic_was_off: false });
        assert_eq!(Live.with_sound(false).with_sound(true), Live);
        assert_eq!(MicOff.with_sound(false), SoundOff { mic_was_off: true });
        assert_eq!(MicOff.with_sound(false).with_sound(true), MicOff);
    }

    #[test]
    fn turning_the_microphone_on_while_sound_is_off_brings_both_back() {
        assert_eq!(SoundOff { mic_was_off: true }.with_mic(true), Live);
        assert_eq!(SoundOff { mic_was_off: false }.with_mic(true), Live);
    }

    #[test]
    fn turning_the_microphone_off_while_sound_is_off_keeps_it_off_afterwards() {
        let state = SoundOff { mic_was_off: false }.with_mic(false);
        assert_eq!(state, SoundOff { mic_was_off: true });
        assert_eq!(state.with_sound(true), MicOff);
    }

    #[test]
    fn the_microphone_is_never_live_while_sound_is_off_and_repeats_change_nothing() {
        for state in [
            Live,
            MicOff,
            SoundOff { mic_was_off: false },
            SoundOff { mic_was_off: true },
        ] {
            assert!(!state.sound_off() || state.mic_muted(), "{state:?}");
            assert_eq!(state.with_sound(!state.sound_off()), state);
        }
        // Muting again while sound is off is a choice, not a repeat: it sticks (above).
        assert_eq!(Live.with_mic(true), Live);
        assert_eq!(MicOff.with_mic(false), MicOff);
        assert_eq!(LocalAudio::default(), MicOff);
    }
}
