//! Connects received Opus tracks to one communication output: each route's own gain (the
//! person's), then the call's output volume and sound off on the route's mixer input, then the
//! echo reference after the mixer, which sees exactly what the call plays. Papo's own playback
//! joins the same mixer at unity (`local_playback.rs`), so sound off and the output volume never
//! reach it, and the reference holds it too. One mixer, so the call's sound waits no extra
//! period for it. Which device plays it all is `speaker.rs`'s.

use crate::{
    MediaDevices,
    audio::AudioMix,
    diagnostics, jitter_budget,
    mic::{gain, pcm_caps},
    opus_latency,
    pipeline::{Branch, MediaResult, RequestedPad, element, filter, live_silence, pad, queue},
    speaker::{Speaker, SpeakerUpdate},
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{AudioRoute, AudioTarget, MediaReportKind, PlaybackSettings};
use std::collections::HashMap;

/// The most sound the queue before the speaker holds. The speaker plays each buffer at its time
/// plus the graph's latency, and sound reaches the queue well before that: in a call the latency
/// is 270 ms once the jitter buffer and decoder count, while received packets in order pass
/// straight through them. Holding more adds no delay; holding less makes the leaky queue drop
/// old sound for new, and the output stutters (measured at 120 ms: 1 buffer in 14 played).
const SPEAKER_FEED_NS: u64 = 1_000_000_000;

/// A received track's branch and its input on the mixer.
struct Route {
    track: String,
    mixer_input: gst::Pad,
    _branch: Branch,
}

/// The call's sound as a whole, set on every route's mixer input: the output volume, muted while
/// sound is off. Papo's own playback has inputs of its own, left at unity.
#[derive(Clone, Copy)]
struct CallOutput {
    volume_percent: u16,
    sound_off: bool,
}

impl CallOutput {
    fn apply(self, mixer_input: &gst::Pad) {
        mixer_input.set_property("volume", gain(self.volume_percent));
        mixer_input.set_property("mute", self.sound_off);
    }
}

pub(crate) struct ReceiveAudio {
    routes: HashMap<gst::Pad, Route>,
    mix: AudioMix,
    mixer: gst::Element,
    output: CallOutput,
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
        output_volume_percent: u16,
        echo_reference: Option<gst::Element>,
    ) -> MediaResult<Self> {
        let mixer = element("audiomixer")?;
        mixer.set_property("ignore-inactive-pads", true);
        let feed = queue(0, SPEAKER_FEED_NS)?;
        let mut chain = vec![mixer.clone()];
        if let Some(probe) = echo_reference {
            // The processor refuses a reference at another format than its own (measured).
            chain.extend([filter(&pcm_caps())?, probe]);
        }
        chain.extend([
            element("audioconvert")?,
            element("audioresample")?,
            feed.clone(),
        ]);
        let output = Branch::attach(graph, chain, None, None)?;
        // A device-free silence keeps the output flowing while nobody else's audio arrives, so the
        // speaker can be swapped at any time: a swap waits for data to hold the feed.
        let silence = live_silence()?;
        let silence = Branch::attach(
            graph,
            vec![silence, filter(&pcm_caps())?],
            None,
            Some(RequestedPad::new(&mixer, "sink_%u")?),
        )?;
        let speaker = Speaker::new(graph, pad(&feed, "src")?, devices)?;
        Ok(Self {
            routes: HashMap::new(),
            mix: AudioMix::default(),
            mixer,
            output: CallOutput {
                volume_percent: output_volume_percent,
                sound_off,
            },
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
        if !jitter_budget::set_for_audio(source) {
            diagnostics::jitter_budget_unset();
        }
        let decoder = element("opusdec")?;
        decoder.set_property("plc", true);
        decoder.set_property("use-inband-fec", true);
        opus_latency::follow_packets(&decoder);
        let volume = element("volume")?;
        let target = RequestedPad::new(&self.mixer, "sink_%u")?;
        let mixer_input = target.pad.clone();
        self.output.apply(&mixer_input);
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
            Some(target),
        );
        match result {
            Ok(branch) => {
                let route = Route {
                    track,
                    mixer_input,
                    _branch: branch,
                };
                self.routes.insert(source.clone(), route);
            }
            Err(error) => {
                self.mix.detach(&track);
                return Err(error);
            }
        }
        Ok(())
    }

    pub fn detach(&mut self, pad: &gst::Pad) {
        if let Some(route) = self.routes.remove(pad) {
            self.mix.detach(&route.track);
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

    pub fn set_sound_off(&mut self, off: bool) {
        self.output.sound_off = off;
        self.apply_output();
    }

    pub fn set_output_volume(&mut self, percent: u16) {
        self.output.volume_percent = percent;
        self.apply_output();
    }

    fn apply_output(&self) {
        for route in self.routes.values() {
            self.output.apply(&route.mixer_input);
        }
    }

    /// The mixer Papo's own playback joins.
    pub fn mixer(&self) -> &gst::Element {
        &self.mixer
    }

    pub fn playback(&mut self, target: AudioTarget, settings: PlaybackSettings) {
        self.mix.playback(target, settings);
    }

    /// Moves the output to the device the host's choice says; see [`Speaker::update`].
    pub async fn update_speaker(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
    ) -> MediaResult<SpeakerUpdate> {
        self.speaker.update(graph, devices).await
    }

    /// The fallback report from opening the first output, if any.
    pub fn speaker_fallback(&mut self) -> Option<MediaReportKind> {
        self.speaker.fallback_change()
    }

    /// Stops the call's output for good: the call is ending.
    pub fn silence(&mut self) {
        self.speaker.silence();
    }

    pub fn drain(&mut self) {
        self.routes.clear();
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

    /// A received track's pad, standing for the peer's (any caps, as the peer's RTP).
    fn track(graph: &gst::Pipeline) -> gst::Pad {
        let source = element("fakesrc").unwrap();
        graph.add(&source).unwrap();
        pad(&source, "src").unwrap()
    }

    /// The call's output on a route's mixer input: its factor and whether it is muted.
    fn output_on(audio: &ReceiveAudio, track: &gst::Pad) -> (f64, bool) {
        let input = &audio.routes[track].mixer_input;
        (input.property("volume"), input.property("mute"))
    }

    #[test]
    fn output_volume_and_sound_off_are_independent() {
        gst::init().unwrap();
        let graph = gst::Pipeline::new();
        let mut audio = ReceiveAudio::new(&graph, &FakeOutput, false, 150, None).unwrap();
        let first = track(&graph);
        audio.attach(&graph, &first, "a".into()).unwrap();
        assert_eq!(output_on(&audio, &first), (1.5, false));
        audio.set_sound_off(true);
        audio.set_output_volume(40);
        assert_eq!(output_on(&audio, &first), (0.4, true));
        audio.set_sound_off(false);
        assert_eq!(output_on(&audio, &first), (0.4, false));
    }

    #[test]
    fn sound_off_mutes_every_route_from_the_start_on_command_and_when_one_arrives() {
        gst::init().unwrap();
        let graph = gst::Pipeline::new();
        let mut audio = ReceiveAudio::new(&graph, &FakeOutput, true, 100, None).unwrap();
        let first = track(&graph);
        audio.attach(&graph, &first, "a".into()).unwrap();
        assert!(output_on(&audio, &first).1);
        audio.set_sound_off(false);
        audio.set_output_volume(120);
        let second = track(&graph);
        audio.attach(&graph, &second, "b".into()).unwrap();
        assert_eq!(output_on(&audio, &second), (1.2, false));
        audio.set_sound_off(true);
        assert!(output_on(&audio, &first).1 && output_on(&audio, &second).1);
    }
}
