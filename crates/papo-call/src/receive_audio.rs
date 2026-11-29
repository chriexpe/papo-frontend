//! Connects received Opus tracks to one communication output, with per-route gain before mixing
//! and the call's own output mute (sound off) after it.

use crate::{
    audio::AudioMix,
    mic::pcm_caps,
    pipeline::{Branch, MediaResult, RequestedPad, element, filter, queue},
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{AudioRoute, AudioTarget, PlaybackSettings};
use std::collections::HashMap;

pub(crate) struct ReceiveAudio {
    branches: HashMap<gst::Pad, (String, Branch)>,
    mix: AudioMix,
    mixer: gst::Element,
    /// The call's sound as a whole: muted while sound is off. Only the call's audio passes it.
    output_volume: gst::Element,
    revision: u64,
    _output: Branch,
}

impl ReceiveAudio {
    pub fn new(graph: &gst::Pipeline, sink: gst::Element, sound_off: bool) -> MediaResult<Self> {
        let mixer = element("audiomixer")?;
        mixer.set_property("ignore-inactive-pads", true);
        let output_volume = element("volume")?;
        output_volume.set_property("mute", sound_off);
        let output = Branch::attach(
            graph,
            vec![
                mixer.clone(),
                output_volume.clone(),
                element("audioconvert")?,
                element("audioresample")?,
                queue(0, 120_000_000)?,
                sink,
            ],
            None,
            None,
        )?;
        Ok(Self {
            branches: HashMap::new(),
            mix: AudioMix::default(),
            mixer,
            output_volume,
            revision: 0,
            _output: output,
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

    pub fn drain(&mut self) {
        self.branches.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_off_mutes_the_call_output_from_the_start_and_on_command() {
        gst::init().unwrap();
        let graph = gst::Pipeline::new();
        let sink = element("fakesink").unwrap();
        let audio = ReceiveAudio::new(&graph, sink, true).unwrap();
        assert!(audio.output_volume.property::<bool>("mute"));
        audio.set_sound_off(false);
        assert!(!audio.output_volume.property::<bool>("mute"));
        audio.set_sound_off(true);
        assert!(audio.output_volume.property::<bool>("mute"));
    }
}
