//! The voice recorder against synthetic devices: a live tone at half scale stands for each
//! microphone (each remembered, to see what is open and where), and the SDK's own sink probe
//! reads what staging would. Checks what is recorded (Ogg Opus, its length, the tone, no tags
//! beyond the encoder's), every ending, and who has the microphone beside a test. Calls are
//! `voice_recorder_calls.rs`.

mod recording_host;

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as gst_app;
use papo_call::MicrophoneTestSettings;
use papo_sdk::{
    AudioProcessing, RecorderEnd, RecorderFailure, RecorderRefusal, SinkEnding, VoiceRecorder,
    recording_sink,
};
use recording_host::{BUDGET, Host, SETTINGS, eventually, factory, start};
use std::{sync::Arc, time::Duration};

/// What an Ogg Opus file decodes to: its length in milliseconds and its loudness (RMS, of
/// full scale).
fn decode(bytes: &[u8]) -> (u64, f64) {
    let graph = gst::Pipeline::new();
    let source = gst_app::AppSrc::builder().build();
    let demux = gst::ElementFactory::make("oggdemux").build().unwrap();
    let decoder = gst::ElementFactory::make("opusdec").build().unwrap();
    let convert = gst::ElementFactory::make("audioconvert").build().unwrap();
    let format = gst::ElementFactory::make("capsfilter")
        .property(
            "caps",
            gst::Caps::builder("audio/x-raw")
                .field("format", "S16LE")
                .field("rate", 48_000i32)
                .field("channels", 1i32)
                .build(),
        )
        .build()
        .unwrap();
    let output = gst_app::AppSink::builder().sync(false).build();
    graph
        .add_many([
            source.upcast_ref(),
            &demux,
            &decoder,
            &convert,
            &format,
            output.upcast_ref(),
        ])
        .unwrap();
    source.link(&demux).unwrap();
    gst::Element::link_many([&decoder, &convert, &format, output.upcast_ref()]).unwrap();
    let decoder_in = decoder.static_pad("sink").unwrap();
    demux.connect_pad_added(move |_, pad| {
        let _ = pad.link(&decoder_in);
    });
    graph.set_state(gst::State::Playing).unwrap();
    source
        .push_buffer(gst::Buffer::from_slice(bytes.to_vec()))
        .unwrap();
    source.end_of_stream().unwrap();
    let (mut frames, mut squares) = (0_u64, 0_f64);
    while let Ok(sample) = output.pull_sample() {
        let map = sample.buffer().unwrap().map_readable().unwrap();
        for bytes in map.as_chunks::<2>().0 {
            let value = f64::from(i16::from_le_bytes(*bytes)) / 32_768.0;
            squares += value * value;
            frames += 1;
        }
    }
    graph.set_state(gst::State::Null).unwrap();
    let rms = if frames == 0 {
        0.0
    } else {
        (squares / frames as f64).sqrt()
    };
    (frames * 1_000 / 48_000, rms)
}

/// The Opus comment header's vendor string and how many comments follow it (RFC 7845 §5.2).
fn opus_tags(bytes: &[u8]) -> (String, u32) {
    let at = bytes
        .windows(8)
        .position(|window| window == b"OpusTags")
        .expect("a comment header");
    let field =
        |offset: usize| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
    let vendor_length = field(at + 8);
    let vendor = String::from_utf8_lossy(&bytes[at + 12..at + 12 + vendor_length]).into_owned();
    let comments = field(at + 12 + vendor_length);
    (vendor, u32::try_from(comments).unwrap())
}

#[test]
fn a_recording_is_ogg_opus_as_long_as_what_was_heard_and_carries_nothing_else() {
    let host = Arc::new(Host::default());
    let factory = factory(&host);
    let (lease, mut probe) = start(&factory);
    let reader = std::thread::spawn(move || {
        let read = probe.read_to_end();
        (read, probe.readings())
    });
    assert!(eventually(|| host.open_microphones().len() == 1));
    std::thread::sleep(Duration::from_millis(1_200));
    lease.stop();
    // The microphone closes first, before the last bytes are written.
    assert!(eventually(|| host.open_microphones().is_empty()));
    let ((bytes, ending), readings) = reader.join().unwrap();
    let Some(SinkEnding::Finished { recorded_ms, end }) = ending else {
        panic!("kept: {ending:?}");
    };
    assert_eq!(end, RecorderEnd::Stopped);
    assert!((1_000..2_000).contains(&recorded_ms), "{recorded_ms} ms");
    assert!(bytes.starts_with(b"OggS"));

    let (decoded_ms, rms) = decode(&bytes);
    assert!(
        decoded_ms.abs_diff(recorded_ms) <= 40,
        "the file plays {decoded_ms} ms of {recorded_ms} ms"
    );
    // A sine at half scale: RMS 0.35, give or take what Opus does to it.
    assert!((0.25..0.45).contains(&rms), "loudness {rms}");

    let (vendor, comments) = opus_tags(&bytes);
    // The encoder's own words ("Encoded with GStreamer opusenc"), nothing of the device.
    assert!(vendor.contains("opus"), "vendor {vendor}");
    assert_eq!(comments, 0, "no tags beyond the encoder's");

    assert!(!readings.is_empty(), "the live display heard it");
    let (_, level) = readings.last().copied().unwrap();
    assert!(
        level.is_some_and(|dbov| (-12..=-6).contains(&dbov)),
        "{level:?} dBov"
    );
}

#[test]
fn a_dropped_lease_closes_the_microphone_and_keeps_nothing() {
    let host = Arc::new(Host::default());
    let factory = factory(&host);
    let (lease, mut probe) = start(&factory);
    assert!(eventually(|| host.open_microphones().len() == 1));
    probe.abandon();
    drop(lease);
    // Closed when the drop returns, so ✕ then 🎙 at once finds the microphone free.
    assert!(host.open_microphones().is_empty());
    assert_eq!(probe.ending(), Some(SinkEnding::Abandoned));
    let (again, _probe) = start(&factory);
    drop(again);
}

#[test]
fn repeated_recordings_leave_no_microphone_or_thread_behind() {
    let host = Arc::new(Host::default());
    let factory = factory(&host);
    for _ in 0..5 {
        let (lease, mut probe) = start(&factory);
        assert!(eventually(|| host.open_microphones().len() == 1));
        std::thread::sleep(Duration::from_millis(150));
        lease.stop();
        let (_, ending) = probe.read_to_end();
        assert!(
            matches!(ending, Some(SinkEnding::Finished { .. })),
            "{ending:?}"
        );
        drop(lease);
        assert!(eventually(|| host.open_microphones().is_empty()));
    }
    assert!(eventually(|| recorder_threads() == 0), "threads left");
}

/// The recorder threads still running in this process (Linux names them).
fn recorder_threads() -> usize {
    let Ok(tasks) = std::fs::read_dir("/proc/self/task") else {
        return 0;
    };
    tasks
        .filter_map(Result::ok)
        .filter(|task| {
            std::fs::read_to_string(task.path().join("comm"))
                .is_ok_and(|name| name.trim() == "papo-recorder")
        })
        .count()
}

#[test]
fn no_microphone_refuses_to_start() {
    let host = Arc::new(Host {
        without_microphone: true,
        ..Host::default()
    });
    let (sink, _probe) = recording_sink(BUDGET);
    assert_eq!(
        factory(&host).record(SETTINGS, sink).err(),
        Some(RecorderRefusal::MicrophoneUnavailable)
    );
}

#[test]
fn a_failing_microphone_fails_the_recording() {
    let host = Arc::new(Host::default());
    let factory = factory(&host);
    let (_lease, mut probe) = start(&factory);
    assert!(eventually(|| host.open_microphones().len() == 1));
    let microphone = host.newest_microphone().unwrap();
    gst::element_error!(microphone, gst::ResourceError::Read, ["unplugged"]);
    let (_, ending) = probe.read_to_end();
    assert_eq!(
        ending,
        Some(SinkEnding::Failed(RecorderFailure::DeviceFailed))
    );
    assert!(eventually(|| host.open_microphones().is_empty()));
}

#[test]
fn a_microphone_test_keeps_the_device_from_a_recording() {
    let host = Arc::new(Host::default());
    let factory = factory(&host);
    let settings = MicrophoneTestSettings {
        input_volume_percent: 100,
        processing: AudioProcessing::OFF,
    };
    let test = factory.device_tests().test_microphone(settings, |_| {});
    assert!(eventually(|| host.open_microphones().len() == 1));
    let (sink, _probe) = recording_sink(BUDGET);
    assert_eq!(
        factory.record(SETTINGS, sink).err(),
        Some(RecorderRefusal::MicrophoneBusy)
    );
    drop(test);
}

#[test]
fn a_microphone_test_waits_for_a_recording_to_let_the_device_go() {
    let host = Arc::new(Host::default());
    let factory = factory(&host);
    let (lease, mut probe) = start(&factory);
    assert!(eventually(|| host.open_microphones().len() == 1));
    let settings = MicrophoneTestSettings {
        input_volume_percent: 100,
        processing: AudioProcessing::OFF,
    };
    let heard = Arc::new(std::sync::Mutex::new(None));
    let kept = Arc::clone(&heard);
    let test = factory
        .device_tests()
        .test_microphone(settings, move |level| *kept.lock().unwrap() = level);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(host.open_microphones().len(), 1, "only the recording's");
    assert_eq!(*heard.lock().unwrap(), None, "the meter waits");

    probe.abandon();
    drop(lease);
    // Free now: the test opens its own.
    assert!(eventually(|| heard.lock().unwrap().is_some()));
    assert_eq!(host.open_microphones().len(), 1);
    drop(test);
}
