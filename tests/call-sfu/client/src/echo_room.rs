//! A room without devices, for the echo proof. The call's speaker is an appsink. What it plays
//! comes back into an appsrc microphone after a delay and at a gain, as from a loudspeaker
//! across a room to a microphone. Each buffer reaches the microphone once its time has come,
//! stamped with that time, as a microphone delivers what it captured. Near-end noise can join
//! it. Nothing is played or captured on the host, so the call's sound can stay on.

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as gst_app;
use papo_call::{AudioDeviceId, DeviceChoice, MediaDevices};
use papo_sdk::{AudioDeviceKind, CameraFacing};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
};

/// How the sound of one speaker reaches the microphone.
#[derive(Clone, Copy, Debug)]
pub(super) struct EchoPath {
    pub(super) delay_ms: u64,
    /// Linear amplitude factor.
    pub(super) gain: f64,
}

pub(super) struct Room {
    microphone: Arc<Mutex<Option<gst::glib::WeakRef<gst_app::AppSrc>>>>,
    /// One path per speaker the room has, in the order they were added; the last is chosen.
    speakers: Mutex<Vec<EchoPath>>,
    noise: Arc<Mutex<PinkNoise>>,
}

impl Room {
    pub(super) fn new(path: EchoPath) -> Self {
        Self {
            microphone: Arc::default(),
            speakers: Mutex::new(vec![path]),
            noise: Arc::new(Mutex::new(PinkNoise::new(0.0))),
        }
    }

    /// Adds a speaker with its own path and makes it the choice; the host then tells the call.
    pub(super) fn choose_speaker(&self, path: EchoPath) {
        lock(&self.speakers).push(path);
    }

    /// Steady pink noise at the microphone, at `amplitude` (linear, of full scale); `0` stops it.
    pub(super) fn set_noise(&self, amplitude: f64) {
        lock(&self.noise).amplitude = amplitude;
    }

    fn speaker_with(&self, path: EchoPath) -> Option<gst::Element> {
        let sink = gst_app::AppSink::builder()
            .caps(&pcm_caps())
            .sync(true)
            .build();
        let microphone = Arc::clone(&self.microphone);
        let noise = Arc::clone(&self.noise);
        // Sound still crossing the room, oldest first: it is lost if this speaker goes.
        let mut crossing = VecDeque::<gst::Buffer>::new();
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let (Some(now), Some(played)) = (played_at(sink.upcast_ref()), sample.buffer())
                    else {
                        return Ok(gst::FlowSuccess::Ok);
                    };
                    if let Some(mut heard) = across_room(played, path.gain, &mut lock(&noise)) {
                        if let Some(heard) = heard.get_mut() {
                            heard.set_pts(now + gst::ClockTime::from_mseconds(path.delay_ms));
                            heard.set_duration(played.duration());
                        }
                        crossing.push_back(heard);
                    }
                    let target = lock(&microphone).as_ref().and_then(|weak| weak.upgrade());
                    while crossing
                        .front()
                        .and_then(|heard| heard.pts())
                        .is_some_and(|arrival| arrival <= now)
                    {
                        let Some(heard) = crossing.pop_front() else {
                            break;
                        };
                        if let Some(target) = &target {
                            let _ = target.push_buffer(heard);
                        }
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        Some(sink.upcast())
    }
}

impl MediaDevices for Room {
    fn microphone(&self) -> Option<gst::Element> {
        let source = gst_app::AppSrc::builder()
            .caps(&pcm_caps())
            .format(gst::Format::Time)
            .is_live(true)
            // A buffer reaches it up to one speaker buffer (10 ms) after its time.
            .min_latency(20_000_000)
            .build();
        *lock(&self.microphone) = Some(source.downgrade());
        // Wrapped, so the call's microphone settings (`do-timestamp`) can't replace the room's
        // own stamps.
        let room = gst::Bin::new();
        room.add(&source).ok()?;
        let pad = source.static_pad("src")?;
        room.add_pad(&gst::GhostPad::with_target(&pad).ok()?).ok()?;
        Some(room.upcast())
    }

    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        None
    }

    fn speaker(&self) -> Option<gst::Element> {
        let first = lock(&self.speakers)[0];
        self.speaker_with(first)
    }

    fn chosen(&self, kind: AudioDeviceKind) -> DeviceChoice {
        let added = lock(&self.speakers).len();
        match kind {
            AudioDeviceKind::Speaker if added > 1 => DeviceChoice::Listed {
                id: AudioDeviceId::from_stored(format!("room-speaker-{added}")),
                listing: 1,
                selection: added as u64,
            },
            _ => DeviceChoice::SystemDefault,
        }
    }

    fn open_chosen(&self, kind: AudioDeviceKind, id: &AudioDeviceId) -> Option<gst::Element> {
        let index: usize = id.as_str().strip_prefix("room-speaker-")?.parse().ok()?;
        let path = *lock(&self.speakers).get(index.checked_sub(1)?)?;
        match kind {
            AudioDeviceKind::Speaker => self.speaker_with(path),
            AudioDeviceKind::Microphone => None,
        }
    }
}

fn pcm_caps() -> gst::Caps {
    gst::Caps::builder("audio/x-raw")
        .field("format", "S16LE")
        .field("layout", "interleaved")
        .field("rate", 48_000i32)
        .field("channels", 2i32)
        .build()
}

/// The running time `element` plays at now: a synchronised sink calls back as it plays.
fn played_at(element: &gst::Element) -> Option<gst::ClockTime> {
    let clock = element.clock()?;
    clock.time().checked_sub(element.base_time()?)
}

/// `played` at `gain`, with the noise added, as a new buffer.
fn across_room(played: &gst::BufferRef, gain: f64, noise: &mut PinkNoise) -> Option<gst::Buffer> {
    let map = played.map_readable().ok()?;
    let mut heard = Vec::with_capacity(map.len());
    for pair in map.as_chunks::<2>().0 {
        let sample =
            f64::from(i16::from_le_bytes(*pair)) * gain + noise.next() * f64::from(i16::MAX);
        let clamped = sample.clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        heard.extend_from_slice(&clamped.to_le_bytes());
    }
    Some(gst::Buffer::from_mut_slice(heard))
}

/// Deterministic pink noise: a xorshift generator through Paul Kellet's economy filter.
struct PinkNoise {
    amplitude: f64,
    state: u64,
    filter: [f64; 3],
}

impl PinkNoise {
    fn new(amplitude: f64) -> Self {
        Self {
            amplitude,
            state: 0x9E37_79B9_7F4A_7C15,
            filter: [0.0; 3],
        }
    }

    fn next(&mut self) -> f64 {
        if self.amplitude == 0.0 {
            return 0.0;
        }
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        let white = (self.state >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
        let [b0, b1, b2] = &mut self.filter;
        *b0 = 0.99765 * *b0 + white * 0.099_046;
        *b1 = 0.963 * *b1 + white * 0.296_516_4;
        *b2 = 0.57 * *b2 + white * 1.052_691_3;
        // The filter's gain is about 3; scaled back to roughly ±1.
        (*b0 + *b1 + *b2 + white * 0.1848) / 3.0 * self.amplitude
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
