//! Receiver gain follows the server's track routing (user and source), never speaker-list order.
//! A slot is reused by the SFU; every routing update reapplies settings to that slot.
//! Settings belong to one source of one user, so a microphone's gain or mute never reaches
//! the same person's screen-share audio, and the reverse.
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{AudioTarget, PlaybackSettings};
use std::collections::HashMap;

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
            // While identity metadata catches up, an unidentified slot must not bypass a mute:
            // it could be anyone's track, of either source.
            None if self
                .settings
                .values()
                .any(|value| *value != PlaybackSettings::default()) =>
            {
                PlaybackSettings {
                    muted: true,
                    ..Default::default()
                }
            }
            None => PlaybackSettings::default(),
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
