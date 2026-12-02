//! Receiver gain follows the server's track routing (user and source), never speaker-list order.
//! A slot is reused by the SFU; every routing update reapplies settings to that slot.
//! Settings belong to one source of one user, so a microphone's gain or mute never reaches
//! the same person's screen-share audio, and the reverse.
//!
//! A slot the routes don't name yet (routes come over the gateway, sound over UDP) plays only if
//! it is a microphone's and nobody's volume was set apart, so a first syllable isn't lost; a
//! share's sound plays only once the SDK names it, which it does only for shares it asked for.
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{AudioSource, AudioTarget, PlaybackSettings};
use std::collections::HashMap;

/// How the SFU names a microphone slot's track (`papo-audio-N`); any other slot (a share's
/// sound, `papo-screen-audio-N`, or a name this client doesn't know) stays silent until named.
const MICROPHONE_TRACK_PREFIX: &str = "papo-audio-";

#[derive(Default)]
pub(crate) struct AudioMix {
    routes: HashMap<String, AudioTarget>,
    settings: HashMap<AudioTarget, PlaybackSettings>,
    receivers: HashMap<String, gst::Element>,
}
impl AudioMix {
    pub fn route(&mut self, routes: impl IntoIterator<Item = (String, AudioTarget)>) {
        self.routes = routes.into_iter().collect();
        self.apply();
    }
    pub fn playback(&mut self, target: AudioTarget, playback: PlaybackSettings) {
        let playback = PlaybackSettings::new(playback.gain_percent, playback.muted);
        self.settings.insert(target, playback);
        self.apply();
    }
    pub fn attach(&mut self, track: String, volume: gst::Element) {
        self.receivers.insert(track, volume);
        self.apply();
    }
    pub fn detach(&mut self, track: &str) {
        self.receivers.remove(track);
    }

    fn effective(&self, track: &str) -> PlaybackSettings {
        match self.routes.get(track) {
            Some(target) => self.settings.get(target).copied().unwrap_or_default(),
            // While identity metadata catches up, an unidentified microphone slot must not
            // bypass a voice's mute: it could be anyone's. A share's settings never reach a
            // microphone slot, so they don't count.
            None if track.starts_with(MICROPHONE_TRACK_PREFIX)
                && self
                    .settings
                    .iter()
                    .filter(|(target, _)| target.source == AudioSource::Microphone)
                    .all(|(_, value)| *value == PlaybackSettings::default()) =>
            {
                PlaybackSettings::default()
            }
            None => PlaybackSettings {
                muted: true,
                ..Default::default()
            },
        }
    }
    fn apply(&self) {
        for (track, volume) in &self.receivers {
            let setting = self.effective(track);
            volume.set_property("volume", f64::from(setting.gain_percent) / 100.0);
            volume.set_property("mute", setting.muted);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use papo_sdk::Uuid;

    fn mic(user: u128) -> AudioTarget {
        AudioTarget::microphone(Uuid::from_u128(user))
    }
    #[test]
    fn reused_slot_follows_its_new_owner_and_retains_independent_mute_gain() {
        let mut mix = AudioMix::default();
        mix.playback(
            mic(1),
            PlaybackSettings {
                gain_percent: 175,
                muted: true,
            },
        );
        mix.route([("papo-audio-0".into(), mic(1))]);
        assert_eq!(
            mix.effective("papo-audio-0"),
            PlaybackSettings {
                gain_percent: 175,
                muted: true
            }
        );
        mix.route([("papo-audio-0".into(), mic(2))]);
        assert_eq!(mix.effective("papo-audio-0"), PlaybackSettings::default());
        mix.route([("papo-audio-0".into(), mic(1))]);
        assert!(mix.effective("papo-audio-0").muted);
    }
    #[test]
    fn a_share_s_audio_never_takes_the_same_person_s_microphone_settings() {
        let mut mix = AudioMix::default();
        mix.playback(
            mic(1),
            PlaybackSettings {
                gain_percent: 40,
                muted: true,
            },
        );
        mix.route([
            ("papo-audio-0".into(), mic(1)),
            (
                "papo-screen-audio-0".into(),
                AudioTarget::screen(Uuid::from_u128(1)),
            ),
        ]);
        assert!(mix.effective("papo-audio-0").muted);
        assert_eq!(
            mix.effective("papo-screen-audio-0"),
            PlaybackSettings::default()
        );
        mix.playback(
            AudioTarget::screen(Uuid::from_u128(1)),
            PlaybackSettings {
                gain_percent: 150,
                muted: false,
            },
        );
        assert_eq!(mix.effective("papo-screen-audio-0").gain_percent, 150);
        assert_eq!(mix.effective("papo-audio-0").gain_percent, 40);
    }
    #[test]
    fn a_share_s_slot_is_silent_until_named_and_once_unnamed_again() {
        let mut mix = AudioMix::default();
        let share = "papo-screen-audio-1";
        assert!(
            mix.effective(share).muted,
            "unnamed, with nothing set apart"
        );
        assert!(
            !mix.effective("papo-audio-3").muted,
            "a microphone's first syllable still plays"
        );
        let (ana, beto) = (Uuid::from_u128(1), Uuid::from_u128(2));
        mix.playback(AudioTarget::screen(ana), PlaybackSettings::new(30, false));
        mix.route([(share.into(), AudioTarget::screen(ana))]);
        assert_eq!(mix.effective(share), PlaybackSettings::new(30, false));
        // The slot reused for another share takes that share's settings, never the last one's.
        mix.route([(share.into(), AudioTarget::screen(beto))]);
        assert_eq!(mix.effective(share), PlaybackSettings::default());
        // Withdrawn (the SDK no longer asks for it): silent before the SFU stops sending.
        mix.route([]);
        assert!(mix.effective(share).muted);
    }
    #[test]
    fn a_share_s_volume_never_silences_a_voice_s_first_syllable() {
        let mut mix = AudioMix::default();
        mix.playback(
            AudioTarget::screen(Uuid::from_u128(1)),
            PlaybackSettings::new(100, true),
        );
        assert!(!mix.effective("papo-audio-2").muted);
        assert!(mix.effective("papo-screen-audio-0").muted);
    }
    #[test]
    fn unknown_tracks_cannot_bypass_overrides_and_gain_is_bounded() {
        let mut mix = AudioMix::default();
        mix.playback(
            mic(1),
            PlaybackSettings {
                gain_percent: 600,
                muted: false,
            },
        );
        assert!(mix.effective("unknown").muted);
        mix.route([("slot".into(), mic(1))]);
        assert_eq!(mix.effective("slot").gain_percent, 200);
    }
    #[test]
    fn actual_volume_element_receives_gain_and_mute_when_route_changes() {
        gst::init().unwrap();
        let volume = gst::ElementFactory::make("volume").build().unwrap();
        let mut mix = AudioMix::default();
        mix.attach("slot".into(), volume.clone());
        mix.playback(
            mic(1),
            PlaybackSettings {
                gain_percent: 150,
                muted: true,
            },
        );
        mix.route([("slot".into(), mic(1))]);
        assert_eq!(volume.property::<f64>("volume"), 1.5);
        assert!(volume.property::<bool>("mute"));
        mix.route([("slot".into(), mic(2))]);
        assert_eq!(volume.property::<f64>("volume"), 1.0);
        assert!(!volume.property::<bool>("mute"));
    }
}
