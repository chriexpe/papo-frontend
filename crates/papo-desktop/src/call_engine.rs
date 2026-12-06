//! The call engine the SDK client is made with, and the parts of it the settings reach
//! (`docs/design.md` §17.9): GStreamer's media factory over the devices chosen in Voice and
//! video, and those devices.
//!
//! Owns making them, once, at launch; choosing devices is `call_devices`', the settings
//! `voice_settings`'.

use std::sync::Arc;

use crate::call_devices::CallDevices;
use crate::voice_settings::VoiceStore;

/// The call engine and what the settings reach of it: GStreamer's, opening the devices chosen
/// in Voice and video (`call_devices`) and offering each call to the players sharing Papo's
/// local playback. Building it starts nothing: GStreamer starts with the first call, the first
/// player, or the first time something lists the devices.
pub(crate) struct CallMedia {
    pub(crate) factory: Arc<papo_call::GstreamerMediaFactory>,
    pub(crate) devices: Arc<CallDevices>,
}

impl CallMedia {
    pub(crate) fn new(
        prefs: &rune::prefs::Prefs,
        local_playback: &papo_call::LocalPlayback,
    ) -> CallMedia {
        let voice = VoiceStore::read(prefs);
        let chosen = voice.settings();
        let devices = Arc::new(CallDevices::new(
            chosen.microphone.as_ref().map(|device| device.id.clone()),
            chosen.speaker.as_ref().map(|device| device.id.clone()),
            chosen.camera.as_ref().map(|device| device.id.clone()),
        ));
        let factory = papo_call::GstreamerMediaFactory::new(
            Arc::clone(&devices) as Arc<dyn papo_call::MediaDevices>,
            receive_slots(),
        )
        .with_local_playback(local_playback.clone());
        CallMedia {
            factory: Arc::new(factory),
            devices,
        }
    }
}

/// The lines the call engine receives on: how many videos a call receives at once is its
/// `video` (§17.12 caps the video tiles at it, so a larger number shows more).
pub(crate) fn receive_slots() -> papo_call::ReceiveSlots {
    papo_call::ReceiveSlots::default()
}

/// How many videos the client's call receives at once.
pub(crate) fn received_videos() -> usize {
    usize::from(receive_slots().video)
}
