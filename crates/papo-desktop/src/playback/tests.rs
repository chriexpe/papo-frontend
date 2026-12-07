//! Playback against real GStreamer: media made by GStreamer itself (VP8 and Vorbis in `WebM`, as
//! the base and good plugins every Linux build has), probed from memory. Players run on the
//! system clock, so they are checked in the app, not here.

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use gstreamer as gst;
use gstreamer::prelude::*;

use super::*;

/// Whether this machine has the elements the tests encode with (GStreamer's base and good
/// plugins: every Linux build of Papo needs them; a test without them checks nothing here).
fn encoders_installed() -> bool {
    papo_call::init_gstreamer().is_ok()
        && [
            "vp8enc",
            "vorbisenc",
            "webmmux",
            "oggmux",
            "videotestsrc",
            "audiotestsrc",
        ]
        .iter()
        .all(|name| gst::ElementFactory::find(name).is_some())
}

/// A `WebM` of `seconds` (30 frames a second at `size_px`, with a Vorbis track when `sound`),
/// encoded to a file and read back.
fn webm(size_px: [i32; 2], seconds: i32, sound: bool) -> Arc<[u8]> {
    papo_call::init_gstreamer().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("clip.webm");
    let frames = seconds * 30;
    let mut description = format!(
        "videotestsrc num-buffers={frames} ! video/x-raw,width={},height={},framerate=30/1 \
         ! vp8enc deadline=1 ! webmmux name=mux ! filesink location={}",
        size_px[0],
        size_px[1],
        path.display()
    );
    if sound {
        // 1,024 samples a buffer at 44.1 kHz: enough buffers for the same length.
        let buffers = seconds * 44_100 / 1_024 + 1;
        let _ = write!(
            description,
            " audiotestsrc num-buffers={buffers} ! audioconvert ! vorbisenc ! mux."
        );
    }
    let pipeline = gst::parse::launch(&description).unwrap();
    pipeline.set_state(gst::State::Playing).unwrap();
    let bus = pipeline.bus().unwrap();
    let message = bus
        .timed_pop_filtered(
            gst::ClockTime::from_seconds(30),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        )
        .unwrap();
    assert!(matches!(message.view(), gst::MessageView::Eos(_)));
    pipeline.set_state(gst::State::Null).unwrap();
    Arc::from(std::fs::read(path).unwrap())
}

/// An Ogg Vorbis of `seconds`: a tone for its first half, silence for its second.
fn ogg(seconds: i32) -> Arc<[u8]> {
    papo_call::init_gstreamer().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("tone.ogg");
    let half = seconds * 44_100 / 1_024 / 2;
    let description = format!(
        "concat name=c ! audioconvert ! vorbisenc ! oggmux ! filesink location={} \
         audiotestsrc num-buffers={half} wave=sine ! audio/x-raw,rate=44100,channels=2 ! c. \
         audiotestsrc num-buffers={half} wave=silence ! audio/x-raw,rate=44100,channels=2 ! c.",
        path.display()
    );
    let pipeline = gst::parse::launch(&description).unwrap();
    pipeline.set_state(gst::State::Playing).unwrap();
    let bus = pipeline.bus().unwrap();
    let message = bus
        .timed_pop_filtered(
            gst::ClockTime::from_seconds(30),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        )
        .unwrap();
    assert!(matches!(message.view(), gst::MessageView::Eos(_)));
    pipeline.set_state(gst::State::Null).unwrap();
    Arc::from(std::fs::read(path).unwrap())
}

#[test]
fn reading_audio_gives_its_length_and_finished_waveform() {
    if !encoders_installed() {
        return;
    }
    let stop = AtomicBool::new(false);
    let read = engine(papo_call::LocalPlayback::new())
        .read_audio(ogg(4), Some(60_000), &|_| {}, &stop)
        .unwrap();
    let duration_ms = read.duration_ms.unwrap();
    assert!((3_800..=4_200).contains(&duration_ms), "{duration_ms} ms");
    let waveform = read.waveform.unwrap();
    assert!(waveform.is_complete());
    let bars = waveform.bars(8);
    // The tone, then silence.
    assert!(bars[1].unwrap() > 0.9, "{bars:?}");
    assert!(bars[6].unwrap() < 0.05, "{bars:?}");
}

#[test]
fn audio_longer_than_allowed_gives_its_length_only() {
    if !encoders_installed() {
        return;
    }
    let stop = AtomicBool::new(false);
    let read = engine(papo_call::LocalPlayback::new())
        .read_audio(ogg(4), Some(1_000), &|_| {}, &stop)
        .unwrap();
    assert!(
        read.duration_ms
            .is_some_and(|duration_ms| duration_ms > 1_000)
    );
    assert_eq!(read.waveform, None);
}

#[test]
fn media_without_sound_has_no_waveform() {
    if !encoders_installed() {
        return;
    }
    let stop = AtomicBool::new(false);
    let read = engine(papo_call::LocalPlayback::new()).read_audio(
        webm([64, 48], 1, false),
        None,
        &|_| {},
        &stop,
    );
    assert_eq!(read.err(), Some(PlaybackFailure::Unsupported));
}

#[test]
fn a_frame_fits_its_box_keeping_its_shape_and_even_sides() {
    assert_eq!(fitted_frame([1920, 1080], [896, 800]), [896, 504]);
    assert_eq!(fitted_frame([1080, 1920], [896, 800]), [450, 800]);
    // Never enlarged.
    assert_eq!(fitted_frame([640, 360], [1792, 1600]), [640, 360]);
    // Odd sides become even, never below two.
    assert_eq!(fitted_frame([641, 361], [2000, 2000]), [640, 360]);
    assert_eq!(fitted_frame([4000, 1], [100, 100]), [100, 2]);
}

#[test]
fn a_probe_reads_length_size_sound_and_the_first_frame_at_the_box() {
    if !encoders_installed() {
        return;
    }
    let bytes = webm([320, 240], 1, true);
    let probe = engine(papo_call::LocalPlayback::new())
        .probe(in_memory(bytes), [160, 160])
        .unwrap();
    let duration_ms = probe.info.duration_ms.unwrap();
    assert!((950..=1100).contains(&duration_ms), "{duration_ms} ms");
    assert_eq!(probe.info.video_px, Some([320, 240]));
    assert!(probe.info.has_audio);
    let poster = probe.poster.unwrap();
    assert_eq!(poster.size_px, [160, 120]);
    assert_eq!(poster.planes[0].len(), 160 * 120);
    assert_eq!(poster.planes[1].len(), 160 * 120 / 2);
}

#[test]
fn a_silent_clip_has_no_sound() {
    if !encoders_installed() {
        return;
    }
    let probe = engine(papo_call::LocalPlayback::new())
        .probe(in_memory(webm([64, 48], 1, false)), [64, 64])
        .unwrap();
    assert!(!probe.info.has_audio);
    assert_eq!(probe.poster.unwrap().size_px, [64, 48]);
}

#[test]
fn bytes_that_are_no_media_are_unsupported() {
    let bytes: Arc<[u8]> = Arc::from(vec![0x42_u8; 64 * 1024]);
    let failure = engine(papo_call::LocalPlayback::new())
        .probe(in_memory(bytes), [64, 64])
        .err();
    assert_eq!(failure, Some(PlaybackFailure::Unsupported));
}

#[test]
fn a_cut_file_is_broken_or_unsupported_never_a_hang() {
    if !encoders_installed() {
        return;
    }
    let whole = webm([64, 48], 1, false);
    let cut: Arc<[u8]> = Arc::from(&whole[..whole.len() / 8]);
    // Whatever the demuxer makes of it, the probe answers.
    let _ = engine(papo_call::LocalPlayback::new()).probe(in_memory(cut), [64, 64]);
}

#[test]
#[ignore = "the packaging gate, run inside the Flatpak runtime on PAPO_GATE_MEDIA"]
#[expect(
    clippy::print_stderr,
    reason = "the gate reports what it saw to whoever runs it"
)]
fn the_packaging_gate_plays_or_refuses_its_media() {
    struct Count(AtomicUsize);
    impl FrameSink for Count {
        fn frame(&self, _frame: PackedNv12) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    // Colon-separated files; PAPO_GATE_EXPECT is "play" (the codec extension present) or
    // "unsupported" (absent: the MP4's H.264 has no software decoder).
    let media = std::env::var("PAPO_GATE_MEDIA").unwrap();
    let expect = std::env::var("PAPO_GATE_EXPECT").unwrap();
    for path in media.split(':') {
        let bytes: Arc<[u8]> = Arc::from(std::fs::read(path).unwrap());
        let name = path.rsplit('/').next().unwrap_or(path);
        let probe = engine(papo_call::LocalPlayback::new())
            .probe(in_memory(Arc::clone(&bytes)), [896, 504]);
        let video = std::path::Path::new(name)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"));
        if expect == "unsupported" && video {
            eprintln!("GATE {name}: {:?}", probe.as_ref().err());
            assert_eq!(probe.err(), Some(PlaybackFailure::Unsupported));
            continue;
        }
        let info = probe.unwrap().info;
        let count = Arc::new(Count(AtomicUsize::new(0)));
        let player = engine(papo_call::LocalPlayback::new()).open(
            in_memory(bytes),
            PlayerSetup {
                frame_px: Some([896, 504]),
                playing: true,
                start_ms: 0,
                muted: true,
                volume: 0.0,
                looping: false,
            },
            Some(Arc::clone(&count) as Arc<dyn FrameSink>),
            Arc::new(|| {}),
        );
        std::thread::sleep(std::time::Duration::from_secs(3));
        let status = player.status();
        let frames = count.0.load(Ordering::Relaxed);
        eprintln!("GATE {name}: {info:?}, {status:?}, {frames} frames");
        assert!(status.position_ms > 1_000, "{name} plays");
        if info.video_px.is_some() {
            assert!(frames > 30, "{name} draws frames");
        }
    }
}

/// Bytes read only by ranges, as a stream serves them, counting the reads.
struct Ranged {
    bytes: Arc<[u8]>,
    reads: AtomicUsize,
}

impl ByteSource for Ranged {
    fn length_bytes(&self) -> Option<u64> {
        Some(self.bytes.len() as u64)
    }

    fn read(&self, offset: u64, length: u64) -> Option<Vec<u8>> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        in_memory(Arc::clone(&self.bytes)).read(offset, length)
    }
}

#[test]
fn player_exit_waits_for_a_native_appsrc_read_after_the_ui_drops_the_player() {
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    struct Held {
        started: mpsc::Sender<()>,
        release: Mutex<Option<mpsc::Receiver<()>>>,
    }
    impl ByteSource for Held {
        fn length_bytes(&self) -> Option<u64> {
            Some(128)
        }
        fn read(&self, _: u64, _: u64) -> Option<Vec<u8>> {
            if let Some(release) = self.release.lock().unwrap().take() {
                self.started.send(()).unwrap();
                let _ = release.recv();
            }
            None
        }
    }

    let (started, reading) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let source = Arc::new(Held {
        started,
        release: Mutex::new(Some(held)),
    });
    let weak = Arc::downgrade(&source);
    let gst = engine(papo_call::LocalPlayback::new());
    let player = gst.open(
        source,
        PlayerSetup {
            frame_px: None,
            playing: false,
            start_ms: 0,
            muted: true,
            volume: 0.0,
            looping: false,
        },
        None,
        Arc::new(|| {}),
    );
    reading
        .recv_timeout(Duration::from_secs(5))
        .expect("GStreamer requested bytes");
    drop(player);
    let (done, drained) = mpsc::channel();
    let fence = std::thread::spawn(move || {
        gst.drain();
        done.send(()).unwrap();
    });
    assert_eq!(
        drained.recv_timeout(Duration::from_millis(50)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    release.send(()).unwrap();
    drained.recv_timeout(Duration::from_secs(5)).unwrap();
    fence.join().unwrap();
    assert!(
        weak.upgrade().is_none(),
        "the native byte source was released"
    );
}

#[test]
fn a_video_probes_through_ranged_reads() {
    if !encoders_installed() {
        return;
    }
    let source = Arc::new(Ranged {
        bytes: webm([320, 240], 4, false),
        reads: AtomicUsize::new(0),
    });
    let probe = engine(papo_call::LocalPlayback::new())
        .probe(Arc::clone(&source) as Arc<dyn ByteSource>, [160, 160])
        .unwrap();
    assert_eq!(probe.info.video_px, Some([320, 240]));
    assert!(probe.poster.is_some(), "its first frame, read by ranges");
    assert!(source.reads.load(Ordering::Relaxed) > 0);
}

/// Waits up to `timeout` for `condition` to hold, panicking with `what` otherwise.
fn wait_until(timeout: std::time::Duration, what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + timeout;
    while !condition() {
        assert!(std::time::Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Counts delivered frames and records the mean luma of the newest frame's Y plane.
struct FrameProbe {
    count: AtomicUsize,
    last_luma: std::sync::atomic::AtomicU8,
}

impl FrameProbe {
    fn new() -> Arc<FrameProbe> {
        Arc::new(FrameProbe {
            count: AtomicUsize::new(0),
            last_luma: std::sync::atomic::AtomicU8::new(128),
        })
    }

    fn count(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }

    fn last_luma(&self) -> u8 {
        self.last_luma.load(Ordering::Acquire)
    }
}

impl FrameSink for FrameProbe {
    fn frame(&self, frame: PackedNv12) {
        let y_plane = &frame.planes[0];
        if !y_plane.is_empty() {
            let sum: u64 = y_plane.iter().map(|&byte| u64::from(byte)).sum();
            #[expect(clippy::cast_possible_truncation, reason = "mean of u8 samples")]
            let mean = (sum / y_plane.len() as u64) as u8;
            self.last_luma.store(mean, Ordering::Release);
        }
        self.count.fetch_add(1, Ordering::Release);
    }
}

/// A `WebM` with only one keyframe at the very start (`keyframe-mode=disabled` and
/// `keyframe-max-dist=9999`), black for `dark_frames` frames followed by white for
/// `bright_frames` frames at 30 fps.
fn single_keyframe_two_tone_webm(
    size_px: [i32; 2],
    dark_frames: i32,
    bright_frames: i32,
) -> Arc<[u8]> {
    papo_call::init_gstreamer().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("single-kf.webm");
    let description = format!(
        "concat name=c ! vp8enc deadline=1 keyframe-mode=disabled keyframe-max-dist=9999 \
         ! webmmux ! filesink location={} \
         videotestsrc pattern=black num-buffers={dark_frames} \
         ! video/x-raw,width={},height={},framerate=30/1 ! c. \
         videotestsrc pattern=white num-buffers={bright_frames} \
         ! video/x-raw,width={},height={},framerate=30/1 ! c.",
        path.display(),
        size_px[0],
        size_px[1],
        size_px[0],
        size_px[1],
    );
    let pipeline = gst::parse::launch(&description).unwrap();
    pipeline.set_state(gst::State::Playing).unwrap();
    let bus = pipeline.bus().unwrap();
    let message = bus
        .timed_pop_filtered(
            gst::ClockTime::from_seconds(30),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        )
        .unwrap();
    assert!(matches!(message.view(), gst::MessageView::Eos(_)));
    pipeline.set_state(gst::State::Null).unwrap();
    Arc::from(std::fs::read(path).unwrap())
}

#[test]
fn seeking_a_single_keyframe_video_lands_at_target_not_zero() {
    if !encoders_installed() {
        return;
    }
    // 1.5 s black (45 frames) then 2.5 s white (75 frames), single keyframe at 0:00.
    let bytes = single_keyframe_two_tone_webm([160, 120], 45, 75);
    let probe = FrameProbe::new();
    let gst = gst_engine::GstEngine::new(papo_call::LocalPlayback::new());
    let player = gst.open_gst(
        in_memory(bytes),
        PlayerSetup {
            frame_px: Some([160, 120]),
            playing: false,
            start_ms: 0,
            muted: true,
            volume: 0.0,
            looping: false,
        },
        Some(Arc::clone(&probe) as Arc<dyn FrameSink>),
        Arc::new(|| {}),
    );
    let timeout = std::time::Duration::from_secs(10);
    wait_until(timeout, "initial preroll", || {
        player.status().state == PlayerState::Paused && probe.count() >= 1
    });
    assert!(
        probe.last_luma() < 60,
        "initial frame should be black, got luma {}",
        probe.last_luma()
    );

    // Seeking into the white half of a single-keyframe clip must hold the requested target
    // while seeking, complete AsyncDone, deliver a white frame, and report the live pipeline
    // position at the target (never snap to keyframe 0).
    let before_seek = probe.count();
    player.seek(2_500);
    assert!(player.is_seeking());
    assert_eq!(player.status().position_ms, 2_500);
    wait_until(timeout, "single-keyframe seek completion", || {
        !player.is_seeking() && probe.count() > before_seek && probe.last_luma() > 180
    });
    let pipeline_pos = player
        .pipeline_position_ms()
        .expect("pipeline position after seek");
    assert!(
        (2_300..=2_700).contains(&pipeline_pos),
        "single-keyframe seek pipeline position snapped away from target: {pipeline_pos} ms"
    );
    assert!(
        (2_300..=2_700).contains(&player.status().position_ms),
        "single-keyframe status position mismatch: {} ms",
        player.status().position_ms
    );

    // Move back into the black half so the rapid drag below must actually decode into white.
    let before_reset = probe.count();
    player.seek(300);
    wait_until(timeout, "reset to dark half", || {
        !player.is_seeking() && probe.count() > before_reset && probe.last_luma() < 60
    });

    // Rapid drag seeks coalesce cleanly onto the final target in the white half.
    for target in [700, 1_100, 1_700, 2_200, 2_800] {
        player.seek(target);
        assert_eq!(player.status().position_ms, target);
    }
    wait_until(timeout, "rapid drag final target completion", || {
        !player.is_seeking()
            && probe.last_luma() > 180
            && player
                .pipeline_position_ms()
                .is_some_and(|pos| (2_600..=3_000).contains(&pos))
    });
    let after_drag = player
        .pipeline_position_ms()
        .expect("pipeline position after drag");
    assert!(
        (2_600..=3_000).contains(&after_drag),
        "drag seek settled at wrong pipeline position: {after_drag} ms"
    );

    // Resuming playback advances both status() and live pipeline position and delivers frames.
    let before_play = probe.count();
    player.play();
    wait_until(timeout, "playback progress after seek", || {
        player.status().state == PlayerState::Playing
            && !player.is_seeking()
            && player.status().position_ms >= after_drag + 250
            && player
                .pipeline_position_ms()
                .is_some_and(|pos| pos >= after_drag + 250)
            && probe.count() > before_play + 3
    });
}

#[test]
fn ended_player_seek_then_play_batch_resumes_at_explicit_target() {
    if !encoders_installed() {
        return;
    }
    // 0.8 s black (24 frames) then 1.2 s white (36 frames) = 2.0 s clip.
    let bytes = single_keyframe_two_tone_webm([160, 120], 24, 36);
    let probe = FrameProbe::new();
    let gst = gst_engine::GstEngine::new(papo_call::LocalPlayback::new());
    let player = gst.open_gst(
        in_memory(bytes),
        PlayerSetup {
            frame_px: Some([160, 120]),
            playing: true,
            start_ms: 0,
            muted: true,
            volume: 0.0,
            looping: false,
        },
        Some(Arc::clone(&probe) as Arc<dyn FrameSink>),
        Arc::new(|| {}),
    );
    let timeout = std::time::Duration::from_secs(10);
    wait_until(timeout, "initial playback EOS", || {
        player.status().state == PlayerState::Ended
    });

    // Drain Seek(1_100) followed by Play in a single Worker::commands batch.
    player.seek_and_play_batch(1_100);
    wait_until(timeout, "Seek+Play after EOS completes", || {
        player.status().state == PlayerState::Playing && !player.is_seeking()
    });
    let resumed_ms = player
        .pipeline_position_ms()
        .expect("pipeline position after Seek+Play");
    assert!(
        resumed_ms >= 900,
        "explicit seek target was lost to Play-after-EOS replay: {resumed_ms} ms"
    );
    assert!(!player.is_seeking(), "seeking flag must clear on AsyncDone");

    // Position reporting must advance after playback resumes (not stay frozen).
    wait_until(timeout, "position advances after Seek+Play", || {
        player.status().position_ms >= resumed_ms + 250
            && player
                .pipeline_position_ms()
                .is_some_and(|pos| pos >= resumed_ms + 250)
    });

    // Wait for EOS again and confirm ordinary Play-after-EOS (without an explicit seek)
    // still replays from 0 and advances.
    wait_until(timeout, "second EOS", || {
        player.status().state == PlayerState::Ended
    });
    player.play();
    wait_until(timeout, "ordinary Play after EOS restarts near 0", || {
        player.status().state == PlayerState::Playing
            && !player.is_seeking()
            && player.pipeline_position_ms().is_some_and(|pos| pos < 700)
    });
    let restarted_ms = player
        .pipeline_position_ms()
        .expect("pipeline position after replay");
    wait_until(timeout, "position advances after ordinary replay", || {
        player.status().position_ms >= restarted_ms + 250
            && player
                .pipeline_position_ms()
                .is_some_and(|pos| pos >= restarted_ms + 250)
    });
}
