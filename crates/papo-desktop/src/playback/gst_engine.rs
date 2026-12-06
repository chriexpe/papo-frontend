//! The GStreamer engine: probes (`probe`) and players, each player a pipeline (`pipeline`)
//! driven by a thread of its own (`gst_engine/worker.rs`), which builds it, applies the
//! interface's commands, follows its bus and lets it go. Here: the engine, and the player's
//! handle, whose calls only queue a command and wake that thread, so none of them waits.
//!
//! A player's sound goes where `LocalPlayback` says: into an open call that takes it, else the
//! player's own device. When that changes, the thread moves it: the old sink is stopped and
//! taken out before the new one is put in, so no sound plays on both, and the player seeks to
//! where it is heard, playing or paused as it was, so none is skipped.

use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};

use gstreamer as gst;
use gstreamer::prelude::*;
use papo_call::{LocalPlayback, PlaybackWatch};

use super::pipeline;
use super::sound_output::{OwnDevice, SoundOutputs};
use super::source::ByteSource;
use super::{
    Changed, Engine, FrameSink, PlaybackFailure, Player, PlayerSetup, PlayerState, PlayerStatus,
    Probe,
};

mod worker;
use worker::Worker;

/// The application message that wakes a player's thread for its commands.
const WAKE: &str = "papo-wake";

/// GStreamer, started on first use, its players' sound going where `outputs` say.
pub(super) struct GstEngine {
    outputs: SoundOutputs,
}

impl GstEngine {
    /// Players whose sound goes into the calls `local` offers, else the system's audio sink.
    pub(super) fn new(local: LocalPlayback) -> GstEngine {
        GstEngine::with_own_device(local, Arc::new(|| pipeline::make("autoaudiosink")))
    }

    /// As [`GstEngine::new`], with the player's own device's sink made by `own_device`.
    pub(super) fn with_own_device(local: LocalPlayback, own_device: OwnDevice) -> GstEngine {
        GstEngine {
            outputs: SoundOutputs::new(local, own_device),
        }
    }

    fn open_player(
        &self,
        bytes: Arc<dyn ByteSource>,
        setup: PlayerSetup,
        sink: Option<Arc<dyn FrameSink>>,
        changed: Changed,
    ) -> GstPlayer {
        let (commands, inbox) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Shared {
            state: PlayerState::Loading,
            duration_ms: None,
            position_ms: setup.start_ms,
            seek_seq: 0,
            seeking: setup.start_ms > 0,
            pipeline: None,
        }));
        let mailbox = Mailbox {
            commands,
            shared: Arc::clone(&shared),
        };
        let outputs = self.outputs.for_player();
        let moved = mailbox.clone();
        let player = GstPlayer {
            _route: outputs.watch(move || moved.send(Command::Reroute)),
            mailbox,
        };
        let worker = Worker {
            setup,
            shared,
            changed,
            inbox,
            outputs,
        };
        let spawned = std::thread::Builder::new()
            .name("papo-player".into())
            .spawn(move || worker.run(bytes, sink));
        if spawned.is_err() {
            player.fail(PlaybackFailure::Unavailable);
        }
        player
    }

    #[cfg(test)]
    pub(super) fn open_gst(
        &self,
        bytes: Arc<dyn ByteSource>,
        setup: PlayerSetup,
        sink: Option<Arc<dyn FrameSink>>,
        changed: Changed,
    ) -> GstPlayer {
        self.open_player(bytes, setup, sink, changed)
    }
}

impl Engine for GstEngine {
    fn probe(
        &self,
        bytes: Arc<dyn ByteSource>,
        poster_px: [u32; 2],
    ) -> Result<Probe, PlaybackFailure> {
        super::probe::probe(bytes, poster_px)
    }

    fn open(
        &self,
        bytes: Arc<dyn ByteSource>,
        setup: PlayerSetup,
        sink: Option<Arc<dyn FrameSink>>,
        changed: Changed,
    ) -> Box<dyn Player> {
        Box::new(self.open_player(bytes, setup, sink, changed))
    }

    fn read_audio(
        &self,
        bytes: Arc<[u8]>,
        ahead_max_ms: Option<u64>,
        progress: &(dyn Fn(papo_sdk_ui::Waveform) + Send + Sync),
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<super::AudioRead, PlaybackFailure> {
        super::peaks::read_audio(bytes, ahead_max_ms, progress, stop)
    }

    fn thumbnails(
        &self,
        bytes: Arc<dyn ByteSource>,
        times_ms: &[u64],
        box_px: [u32; 2],
        each: &(dyn Fn(usize, super::PackedNv12) + Send + Sync),
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<(), PlaybackFailure> {
        super::thumbnails::thumbnails(bytes, times_ms, box_px, each, stop)
    }
}

/// Starts GStreamer for this process (once; later calls return at once).
pub(super) fn init() -> Result<(), PlaybackFailure> {
    papo_call::init_gstreamer().map_err(|_| PlaybackFailure::Unavailable)
}

/// What a pipeline's error means for the person.
pub(super) fn failure_of(error: &gst::message::Error) -> PlaybackFailure {
    let error = error.error();
    let unsupported = matches!(
        error.kind::<gst::StreamError>(),
        Some(
            gst::StreamError::CodecNotFound
                | gst::StreamError::TypeNotFound
                | gst::StreamError::WrongType
        )
    ) || error.kind::<gst::CoreError>() == Some(gst::CoreError::MissingPlugin);
    if unsupported {
        PlaybackFailure::Unsupported
    } else if error.kind::<gst::ResourceError>().is_some() {
        // The audio device (or another resource) refused.
        PlaybackFailure::Unavailable
    } else {
        PlaybackFailure::Broken
    }
}

/// What the interface reads, kept by the player's thread.
struct Shared {
    state: PlayerState,
    duration_ms: Option<u64>,
    /// Where it was last known to be (before the pipeline answers, while a seek is in flight, or
    /// once it ended).
    position_ms: u64,
    /// Generation of the newest seek asked by the interface.
    seek_seq: u64,
    /// A seek is in flight: `status()` keeps `position_ms` instead of querying a flushing or
    /// pre-seek pipeline.
    seeking: bool,
    /// The pipeline, once built: the interface asks it for the position.
    pipeline: Option<gst::Pipeline>,
}

/// What the interface asks a player's thread to do.
enum Command {
    Play,
    Pause,
    Seek(u64, u64),
    Looping(bool),
    Muted(bool),
    Volume(f32),
    FrameBox([u32; 2]),
    /// Where the sound should go may have changed.
    Reroute,
    Stop,
}

/// Commands to a player's thread, which they wake.
#[derive(Clone)]
struct Mailbox {
    commands: mpsc::Sender<Command>,
    shared: Arc<Mutex<Shared>>,
}

impl Mailbox {
    fn wake(&self) {
        let pipeline = self
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pipeline
            .clone();
        // Before the pipeline exists the thread reads its commands as soon as it builds it.
        if let Some(pipeline) = pipeline {
            let _ = pipeline.post_message(gst::message::Application::new(
                gst::Structure::new_empty(WAKE),
            ));
        }
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_err() {
            return;
        }
        self.wake();
    }
}

/// The interface's handle: commands to the thread, state from it.
pub(super) struct GstPlayer {
    mailbox: Mailbox,
    /// Tells the thread when the sound should go elsewhere, while the player lives.
    _route: PlaybackWatch,
}

impl GstPlayer {
    fn send(&self, command: Command) {
        self.mailbox.send(command);
    }

    fn fail(&self, failure: PlaybackFailure) {
        self.mailbox
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .state = PlayerState::Failed(failure);
    }

    fn begin_seek(&self, position_ms: u64) -> u64 {
        let mut shared = self
            .mailbox
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        shared.position_ms = position_ms;
        shared.seek_seq = shared.seek_seq.wrapping_add(1);
        shared.seeking = true;
        shared.seek_seq
    }

    #[cfg(test)]
    pub(super) fn is_seeking(&self) -> bool {
        self.mailbox
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .seeking
    }

    #[cfg(test)]
    pub(super) fn pipeline_position_ms(&self) -> Option<u64> {
        let pipeline = self
            .mailbox
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pipeline
            .clone()?;
        pipeline
            .query_position::<gst::ClockTime>()
            .map(gst::ClockTime::mseconds)
    }

    /// Enqueues `Seek(position_ms)` followed by `Play` before waking the worker, so both are
    /// drained in a single `Worker::commands` batch.
    #[cfg(test)]
    pub(super) fn seek_and_play_batch(&self, position_ms: u64) {
        let seq = self.begin_seek(position_ms);
        let _ = self.mailbox.commands.send(Command::Seek(position_ms, seq));
        let _ = self.mailbox.commands.send(Command::Play);
        self.mailbox.wake();
    }
}

impl Player for GstPlayer {
    fn play(&self) {
        self.send(Command::Play);
    }

    fn pause(&self) {
        self.send(Command::Pause);
    }

    fn seek(&self, position_ms: u64) {
        let seq = self.begin_seek(position_ms);
        self.send(Command::Seek(position_ms, seq));
    }

    fn set_looping(&self, looping: bool) {
        self.send(Command::Looping(looping));
    }

    fn set_muted(&self, muted: bool) {
        self.send(Command::Muted(muted));
    }

    fn set_volume(&self, volume: f32) {
        self.send(Command::Volume(volume));
    }

    fn set_frame_box(&self, box_px: [u32; 2]) {
        self.send(Command::FrameBox(box_px));
    }

    fn status(&self) -> PlayerStatus {
        let (state, known_ms, duration_ms, seeking, pipeline) = {
            let shared = self
                .mailbox
                .shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (
                shared.state,
                shared.position_ms,
                shared.duration_ms,
                shared.seeking,
                shared.pipeline.clone(),
            )
        };
        // Asked of the pipeline outside the lock: the player's thread never waits on it.
        let live = matches!(state, PlayerState::Playing | PlayerState::Paused) && !seeking;
        let position_ms = pipeline
            .filter(|_| live)
            .and_then(|pipeline| pipeline.query_position::<gst::ClockTime>())
            .map_or(known_ms, gst::ClockTime::mseconds);
        PlayerStatus {
            state,
            position_ms,
            duration_ms,
        }
    }
}

impl Drop for GstPlayer {
    fn drop(&mut self) {
        self.send(Command::Stop);
    }
}
