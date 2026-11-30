//! Connects received Opus tracks to one communication output, with per-route gain before mixing
//! and the call's own output mute (sound off) after it. Which device plays it is `speaker.rs`'s.

use crate::{
    MediaDevices,
    audio::AudioMix,
    mic::pcm_caps,
    pipeline::{Branch, MediaResult, RequestedPad, element, filter, pad, queue},
    speaker::Speaker,
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{AudioRoute, AudioTarget, MediaReportKind, PlaybackSettings};
use std::collections::HashMap;

pub(crate) struct ReceiveAudio {
    branches: HashMap<gst::Pad, (String, Branch)>,
    mix: AudioMix,
    mixer: gst::Element,
    /// The call's sound as a whole: muted while sound is off. Only the call's audio passes it.
    output_volume: gst::Element,
    revision: u64,
    // Declared before the chain feeding it, so it is dropped first.
    speaker: Speaker,
    _output: Branch,
    _silence: Branch,
}

impl ReceiveAudio {
    pub fn new(
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
        sound_off: bool,
    ) -> MediaResult<Self> {
        let mixer = element("audiomixer")?;
        mixer.set_property("ignore-inactive-pads", true);
        let output_volume = element("volume")?;
        output_volume.set_property("mute", sound_off);
        let feed = queue(0, 120_000_000)?;
        let output = Branch::attach(
            graph,
            vec![
                mixer.clone(),
                output_volume.clone(),
                element("audioconvert")?,
                element("audioresample")?,
                feed.clone(),
            ],
            None,
            None,
        )?;
        // A device-free silence keeps the output flowing while nobody else's audio arrives, so the
        // speaker can be swapped at any time: a swap waits for data to hold the feed.
        let silence = element("audiotestsrc")?;
        silence.set_property("is-live", true);
        silence.set_property_from_str("wave", "silence");
        let silence = Branch::attach(
            graph,
            vec![silence, filter(&pcm_caps())?],
            None,
            Some(RequestedPad::new(&mixer, "sink_%u")?),
        )?;
        let speaker = Speaker::new(graph, pad(&feed, "src")?, devices)?;
        Ok(Self {
            branches: HashMap::new(),
            mix: AudioMix::default(),
            mixer,
            output_volume,
            revision: 0,
            speaker,
            _output: output,
            _silence: silence,
        })
    }

    pub fn attach(
        &mut self,
        graph: &gst::Pipeline,
        source: &gst::Pad,
        track: String,
    ) -> MediaResult<()> {
        let decoder = element("opusdec")?;
        decoder.set_property("plc", true);
        decoder.set_property("use-inband-fec", true);
        let volume = element("volume")?;
        self.mix.attach(track.clone(), volume.clone());
        let result = Branch::attach(
            graph,
            vec![
                queue(0, 120_000_000)?,
                element("rtpopusdepay")?,
                decoder,
                element("audioconvert")?,
                element("audioresample")?,
                filter(&pcm_caps())?,
                volume,
            ],
            Some(source),
            Some(RequestedPad::new(&self.mixer, "sink_%u")?),
        );
        match result {
            Ok(branch) => {
                self.branches.insert(source.clone(), (track, branch));
            }
            Err(error) => {
                self.mix.detach(&track);
                return Err(error);
            }
        }
        Ok(())
    }

    pub fn detach(&mut self, pad: &gst::Pad) {
        if let Some((track, _)) = self.branches.remove(pad) {
            self.mix.detach(&track);
        }
    }

    pub fn route(&mut self, revision: u64, routes: Vec<AudioRoute>) {
        if revision >= self.revision {
            self.revision = revision;
            self.mix.route(routes.into_iter().map(|route| {
                let target = route.target();
                (route.track_id, target)
            }));
        }
    }

    pub fn set_sound_off(&self, off: bool) {
        self.output_volume.set_property("mute", off);
    }

    pub fn playback(&mut self, target: AudioTarget, settings: PlaybackSettings) {
        self.mix.playback(target, settings);
    }

    /// Moves the output to the device the host's choice says; see [`Speaker::update`].
    pub async fn update_speaker(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
    ) -> MediaResult<Option<MediaReportKind>> {
        self.speaker.update(graph, devices).await
    }

    /// The fallback report from opening the first output, if any.
    pub fn speaker_fallback(&mut self) -> Option<MediaReportKind> {
        self.speaker.fallback_change()
    }

    pub fn drain(&mut self) {
        self.branches.clear();
        self.speaker.drain();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeOutput;
    impl MediaDevices for FakeOutput {
        fn speaker(&self) -> Option<gst::Element> {
            element("fakesink").ok()
        }
    }

    #[test]
    fn sound_off_mutes_the_call_output_from_the_start_and_on_command() {
        gst::init().unwrap();
        let graph = gst::Pipeline::new();
        let audio = ReceiveAudio::new(&graph, &FakeOutput, true).unwrap();
        assert!(audio.output_volume.property::<bool>("mute"));
        audio.set_sound_off(false);
        assert!(!audio.output_volume.property::<bool>("mute"));
        audio.set_sound_off(true);
        assert!(audio.output_volume.property::<bool>("mute"));
    }
}
