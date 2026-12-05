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

/// Parses an Ogg Opus file's pages: `(pre_skip, audio_pages)` where each audio page is
/// `(sequence, completed_packets, granule)`.
fn ogg_audio_pages(bytes: &[u8]) -> (u16, Vec<(u32, u64, u64)>) {
    let mut pos = 0;
    let mut pre_skip = 0_u16;
    let mut page_index = 0_usize;
    let mut total_packets = 0_u64;
    let mut audio_pages = Vec::new();
    while pos < bytes.len() {
        assert_eq!(&bytes[pos..pos + 4], b"OggS", "valid Ogg page magic");
        let granule = u64::from_le_bytes(bytes[pos + 6..pos + 14].try_into().unwrap());
        let sequence = u32::from_le_bytes(bytes[pos + 18..pos + 22].try_into().unwrap());
        let segments = usize::from(bytes[pos + 26]);
        let lacing = &bytes[pos + 27..pos + 27 + segments];
        let body_start = pos + 27 + segments;
        let body_len: usize = lacing.iter().map(|&v| usize::from(v)).sum();
        let body = &bytes[body_start..body_start + body_len];
        if page_index == 0 {
            assert!(body.starts_with(b"OpusHead"));
            pre_skip = u16::from_le_bytes(body[10..12].try_into().unwrap());
        } else if page_index >= 2 {
            let completed = lacing.iter().filter(|&&v| v < 255).count() as u64;
            total_packets += completed;
            if completed > 0 {
                audio_pages.push((sequence, total_packets, granule));
            }
        }
        page_index += 1;
        pos = body_start + body_len;
    }
    (pre_skip, audio_pages)
}

/// A live microphone whose buffers arrive with large (>40 ms) timestamp jumps and `DISCONT`
/// flags, reproducing the condition that makes `opusenc ! oggmux` jump Ogg granules.
struct JitterHost;

impl papo_call::MediaDevices for JitterHost {
    fn microphone(&self) -> Option<gst::Element> {
        let tone = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property("volume", 0.5f64)
            .build()
            .ok()?;
        let src = tone.static_pad("src")?;
        let count = std::sync::atomic::AtomicU64::new(0);
        src.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // Every 3rd buffer, shift PTS forward by an extra 100 ms (> 40 ms tolerance).
            let extra_ns = (n / 3) * 100_000_000;
            if let Some(buffer) = info.buffer_mut() {
                let writable = buffer.make_mut();
                if let Some(pts) = writable.pts() {
                    writable.set_pts(pts + gst::ClockTime::from_nseconds(extra_ns));
                }
                if n > 0 && n.is_multiple_of(3) {
                    writable.set_flags(gst::BufferFlags::DISCONT);
                }
            }
            gst::PadProbeReturn::Ok
        });
        Some(tone)
    }

    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .ok()
    }
}

#[test]
fn large_upstream_timestamp_gaps_keep_contiguous_ogg_granules_and_matching_duration() {
    papo_call::init_gstreamer().unwrap();
    let factory = papo_call::GstreamerMediaFactory::new(
        Arc::new(JitterHost),
        papo_call::ReceiveSlots::default(),
    );
    let (lease, mut probe) = start(&factory);
    let reader = std::thread::spawn(move || probe.read_to_end());
    std::thread::sleep(Duration::from_millis(1_200));
    lease.stop();
    let (bytes, ending) = reader.join().unwrap();
    let Some(SinkEnding::Finished { recorded_ms, end }) = ending else {
        panic!("kept: {ending:?}");
    };
    assert_eq!(end, RecorderEnd::Stopped);
    assert!(recorded_ms >= 800, "recorded {recorded_ms} ms");

    let (decoded_ms, _rms) = decode(&bytes);
    let (pre_skip, pages) = ogg_audio_pages(&bytes);
    assert!(pages.len() >= 2, "expected multiple Ogg audio pages");

    // No skipped page sequence numbers from spurious DISCONT flushes.
    for (index, &(seq, _, _)) in pages.iter().enumerate() {
        assert_eq!(seq, u32::try_from(index + 2).unwrap(), "contiguous seq");
    }
    // Every non-final page matches exact 20 ms (960-sample) packet counts from origin 0.
    for &(seq, cum_packets, granule) in &pages[..pages.len() - 1] {
        assert_eq!(
            granule,
            cum_packets * 960,
            "page {seq} granule must match encoded packets"
        );
    }
    // Final page trims less than one page of padding, and container duration matches decoded.
    let &(last_seq, total_packets, final_granule) = pages.last().unwrap();
    let prev_packets = pages[pages.len() - 2].1;
    let on_last_page = (total_packets - prev_packets) * 960;
    let end_trim = (total_packets * 960)
        .checked_sub(final_granule)
        .expect("final granule never exceeds encoded packets");
    assert!(
        end_trim < on_last_page,
        "page {last_seq} end trim {end_trim} >= {on_last_page}"
    );
    let container_ms = (final_granule - u64::from(pre_skip)) * 1_000 / 48_000;
    assert!(
        container_ms.abs_diff(decoded_ms) <= 40,
        "container {container_ms} ms vs decoded {decoded_ms} ms"
    );
    assert!(
        decoded_ms.abs_diff(recorded_ms) <= 40,
        "decoded {decoded_ms} ms vs recorded {recorded_ms} ms"
    );
    // And the SDK's own inspection, the one a client's editor reads, can cut it, on the same
    // timeline the file plays.
    let info = papo_sdk::inspect_media_bytes(&bytes)
        .expect("the SDK reads the recording")
        .expect("the SDK recognises it as audio");
    let trimming = info
        .trimming
        .expect("the SDK can trim the jittered recording");
    assert_eq!(
        trimming.start_us(),
        0,
        "a recording starts its timeline at zero"
    );
    assert!(
        (trimming.duration_us() / 1_000).abs_diff(decoded_ms) <= 1,
        "SDK grid {} ms vs decoded {decoded_ms} ms",
        trimming.duration_us() / 1_000
    );
}
