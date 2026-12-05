//! Tests of `audio_processing`.

use super::*;
use std::sync::{Arc, Mutex, PoisonError};

/// Whether `webrtcdsp` is here to test. It is optional, and Ubuntu 24.04's plugins-bad lacks
/// it: a test that needs it then says it was not run.
fn webrtcdsp_here() -> bool {
    gst::init().unwrap();
    let here = audio_processing_available();
    if !here {
        eprintln!("not run: webrtcdsp is not installed");
    }
    here
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn processing(echo_cancellation: bool, noise_suppression: bool) -> Processing {
    let reference = EchoReference::new().expect("webrtcdsp is installed");
    Processing::new(
        Some(&reference),
        AudioProcessing {
            echo_cancellation,
            noise_suppression,
            ..AudioProcessing::default()
        },
    )
}

#[test]
fn each_call_has_its_own_reference() {
    if !webrtcdsp_here() {
        return;
    }
    let first = EchoReference::new().unwrap();
    let second = EchoReference::new().unwrap();
    assert_ne!(first.name(), second.name());
}

#[test]
fn only_the_references_own_query_hears_no_upstream_latency() {
    if !webrtcdsp_here() {
        return;
    }
    let reference = EchoReference::new().unwrap();
    let source = gst::ElementFactory::make("audiotestsrc")
        .property("is-live", true)
        .build()
        .unwrap();
    // Synchronised, as the call's speaker is: the graph asks only such sinks.
    let sink = gst::ElementFactory::make("fakesink")
        .property("sync", true)
        .build()
        .unwrap();
    let graph = gst::Pipeline::new();
    graph.add_many([&source, &reference.probe, &sink]).unwrap();
    gst::Element::link_many([&source, &reference.probe, &sink]).unwrap();
    graph.set_state(gst::State::Playing).unwrap();
    let _ = graph.state(gst::ClockTime::from_seconds(5));
    let probe_out = reference.probe.static_pad("src").unwrap();
    // As the graph asks: from the element after the reference.
    let after = sink.static_pad("sink").unwrap();
    let source_latency = || {
        let mut query = gst::query::Latency::new();
        assert!(after.peer_query(&mut query));
        query.result().1
    };
    let before = source_latency();
    assert!(before > gst::ClockTime::ZERO);
    // What the reference's own query hears, seen after the rewrite.
    let heard = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&heard);
    reference.probe.static_pad("sink").unwrap().add_probe(
        gst::PadProbeType::QUERY_UPSTREAM | gst::PadProbeType::PULL,
        move |_, info| {
            if let Some(gst::PadProbeData::Query(query)) = &mut info.data
                && let gst::QueryViewMut::Latency(latency) = query.view_mut()
            {
                lock(&seen).push(latency.result().1);
            }
            gst::PadProbeReturn::Ok
        },
    );
    assert!(probe_out.send_event(gst::event::Latency::new(before)));
    assert_eq!(
        *lock(&heard),
        [gst::ClockTime::ZERO],
        "the reference hears none"
    );
    // The graph's own queries, on the same thread, are left alone.
    lock(&heard).clear();
    assert_eq!(source_latency(), before);
    assert_eq!(*lock(&heard), [before]);
    // And as the graph itself asks, through every sink.
    let mut whole = gst::query::Latency::new();
    assert!(graph.query(&mut whole));
    assert!(whole.result().1 >= before);
    assert!(lock(&heard).iter().all(|seen| *seen == before));
    graph.set_state(gst::State::Null).unwrap();
}

#[test]
fn a_processor_runs_only_the_switches_that_are_on() {
    if !webrtcdsp_here() {
        return;
    }
    let reference = EchoReference::new().unwrap();
    let processing = Processing::new(
        Some(&reference),
        AudioProcessing {
            echo_cancellation: true,
            noise_suppression: false,
            ..AudioProcessing::default()
        },
    );
    let processor = processing.processor().unwrap().unwrap();
    assert_eq!(processor.property::<String>("probe"), reference.name());
    assert!(processor.property::<bool>("echo-cancel"));
    assert!(!processor.property::<bool>("noise-suppression"));
    assert!(!processor.property::<bool>("gain-control"));
    assert!(!processor.property::<bool>("high-pass-filter"));
    assert_eq!(
        detects_speech(&processor),
        speech_detection_available(),
        "it only listens, where this build can"
    );
}

#[test]
fn nothing_switched_on_or_nothing_to_run_leaves_the_microphone_as_it_is() {
    gst::init().unwrap();
    let unavailable = Processing::new(None, AudioProcessing::default());
    assert!(unavailable.processor().unwrap().is_none());
    if webrtcdsp_here() {
        assert!(processing(false, false).processor().unwrap().is_none());
    }
}

#[test]
fn speech_detection_alone_takes_a_processor_only_with_both_switches_off() {
    if !webrtcdsp_here() || !speech_detection_available() {
        return;
    }
    let mut off = processing(false, false);
    assert!(off.detect_speech(true), "captures now get a processor");
    let processor = off.processor().unwrap().unwrap();
    assert!(!processor.property::<bool>("echo-cancel"));
    assert!(!processor.property::<bool>("noise-suppression"));
    assert!(processor.property::<bool>("voice-detection"));
    assert!(off.detect_speech(false));
    assert!(off.processor().unwrap().is_none());

    let mut on = processing(true, true);
    assert!(!on.detect_speech(true), "its processor already detects");
}

#[test]
fn without_a_call_only_noise_is_suppressed() {
    if !webrtcdsp_here() {
        return;
    }
    let both = AudioProcessing {
        echo_cancellation: true,
        noise_suppression: true,
        ..AudioProcessing::default()
    };
    let processor = Processing::without_call(both).processor().unwrap().unwrap();
    assert!(!processor.property::<bool>("echo-cancel"));
    assert!(processor.property::<bool>("noise-suppression"));
    let echo_only = AudioProcessing {
        echo_cancellation: true,
        noise_suppression: false,
        ..AudioProcessing::default()
    };
    assert!(
        Processing::without_call(echo_only)
            .processor()
            .unwrap()
            .is_none()
    );
}

#[test]
fn only_a_different_setting_is_a_change() {
    gst::init().unwrap();
    let mut unavailable = Processing::new(None, AudioProcessing::default());
    assert!(
        !unavailable.change(AudioProcessing::OFF),
        "nothing to rebuild"
    );
    if webrtcdsp_here() {
        let mut processing = processing(true, true);
        assert!(!processing.change(AudioProcessing::default()));
        assert!(processing.change(AudioProcessing::OFF));
        assert!(processing.processor().unwrap().is_none());
    }
}

#[test]
fn the_processor_suppresses_noise_at_the_chosen_level() {
    if !webrtcdsp_here() {
        return;
    }
    for (level, nick) in [
        (NoiseSuppressionLevel::Low, "low"),
        (NoiseSuppressionLevel::Moderate, "moderate"),
        (NoiseSuppressionLevel::High, "high"),
        (NoiseSuppressionLevel::VeryHigh, "very-high"),
    ] {
        let settings = AudioProcessing {
            echo_cancellation: false,
            noise_suppression: true,
            noise_suppression_level: level,
        };
        let processor = Processing::without_call(settings)
            .processor()
            .unwrap()
            .unwrap();
        let value = processor.property_value("noise-suppression-level");
        let chosen = gst::glib::EnumValue::from_value(&value).map(|(_, value)| value.nick());
        assert_eq!(chosen, Some(nick), "{level:?}");
    }
}
