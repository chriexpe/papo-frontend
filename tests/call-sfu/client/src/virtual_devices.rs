//! Virtual PipeWire devices for the device proofs, and the device port that watches what the
//! engine plays on. Nothing here opens a physical microphone: the proof defaults are virtual
//! nodes, and every microphone stream is pinned to its node. When a null sink goes, PipeWire
//! links the output to the session's default sink until the engine moves it; the call's sound is
//! off, so only silence plays there.

use super::Result;
use gst::prelude::*;
use gstreamer as gst;
use papo_call::{AudioDeviceId, DeviceChoice, MediaDevices, SelectedDevices};
use papo_sdk::{AudioDeviceKind, CameraFacing};
use std::{
    process::{Child, Command, Stdio},
    sync::Mutex,
};

/// A virtual microphone: a tone in its own process; killing it is an unplug.
pub(super) struct ToneSource(Child);

impl ToneSource {
    pub(super) fn start(name: &str, freq_hz: u32, volume: f64) -> Result<Self> {
        let props = format!(
            "props,media.class=Audio/Source,node.name={name},node.description={name},\
             priority.session=0,priority.driver=0"
        );
        let process = Command::new("gst-launch-1.0")
            .args(["-q", "audiotestsrc", "is-live=true"])
            .arg(format!("freq={freq_hz}"))
            .arg(format!("volume={volume}"))
            .args([
                "!",
                "audio/x-raw,rate=48000,channels=1",
                "!",
                "pipewiresink",
            ])
            .args(["mode=provide", &format!("client-name={name}")])
            .arg(format!("stream-properties={props}"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self(process))
    }

    pub(super) fn unplug(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for ToneSource {
    fn drop(&mut self) {
        self.unplug();
    }
}

/// A virtual speaker that discards what it gets.
pub(super) struct NullSink(String);

impl NullSink {
    pub(super) fn create(name: &str) -> Result<Self> {
        let props = format!(
            "{{ factory.name=support.null-audio-sink node.name={name} node.description={name} \
             media.class=Audio/Sink object.linger=true priority.session=0 priority.driver=0 \
             audio.position=[FL FR] }}"
        );
        let status = Command::new("pw-cli")
            .args(["create-node", "adapter", &props])
            .stdout(Stdio::null())
            .status()?;
        if !status.success() {
            return Err("pw-cli could not create a null sink".into());
        }
        Ok(Self(name.into()))
    }

    pub(super) fn destroy(&self) {
        let _ = Command::new("pw-cli")
            .args(["destroy", &self.0])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

impl Drop for NullSink {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// The proof's "system default": virtual nodes, never the session's real defaults. Its
/// microphone never moves to another node, so a vanished virtual node can't hand over to a real
/// one.
pub(super) struct ProofDefaults;

impl MediaDevices for ProofDefaults {
    fn microphone(&self) -> Option<gst::Element> {
        let stream = gst::Structure::builder("props")
            .field("node.dont-reconnect", true)
            .field("node.dont-fallback", true)
            .build();
        gst::ElementFactory::make("pipewiresrc")
            .property("target-object", "papo-proof-default-mic")
            .property("stream-properties", stream)
            .build()
            .ok()
    }

    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        None
    }

    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("pulsesink")
            .property("device", "papo-proof-default-speaker")
            .build()
            .ok()
    }
}

/// The chosen devices, watching which output the engine plays on.
pub(super) struct Watched {
    pub(super) inner: SelectedDevices,
    pub(super) speaker: Mutex<Option<gst::glib::WeakRef<gst::Element>>>,
}

impl Watched {
    fn watch(&self, sink: gst::Element) -> gst::Element {
        *self.speaker.lock().unwrap_or_else(|e| e.into_inner()) = Some(sink.downgrade());
        sink
    }

    /// The output device PulseAudio says the call's sink plays on now.
    pub(super) fn speaker_device(&self) -> Option<String> {
        let sink = self
            .speaker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()?
            .upgrade()?;
        sink.property::<Option<String>>("current-device")
    }

    pub(super) fn listed(&self, kind: AudioDeviceKind, name: &str) -> bool {
        self.inner
            .catalog()
            .devices(kind)
            .iter()
            .any(|device| device.id.as_str() == name)
    }

    pub(super) fn choose(&self, kind: AudioDeviceKind, name: &str) {
        self.inner
            .choose(kind, Some(AudioDeviceId::from_stored(name.into())));
    }
}

impl MediaDevices for Watched {
    fn microphone(&self) -> Option<gst::Element> {
        self.inner.microphone()
    }

    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        None
    }

    fn speaker(&self) -> Option<gst::Element> {
        self.inner.speaker().map(|sink| self.watch(sink))
    }

    fn chosen(&self, kind: AudioDeviceKind) -> DeviceChoice {
        self.inner.chosen(kind)
    }

    fn open_chosen(&self, kind: AudioDeviceKind, id: &AudioDeviceId) -> Option<gst::Element> {
        let element = self.inner.open_chosen(kind, id)?;
        Some(match kind {
            AudioDeviceKind::Microphone => element,
            AudioDeviceKind::Speaker => self.watch(element),
        })
    }
}

/// Links in the PipeWire graph that touch `node`.
pub(super) fn links_to(node: &str) -> Result<usize> {
    let out = Command::new("pw-link").arg("-l").output()?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.trim_start().starts_with("|") && line.contains(node))
        .count())
}
