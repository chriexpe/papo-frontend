//! Tests of `transmission_gate`.

use super::*;

fn ms(value: u64) -> Option<gst::ClockTime> {
    Some(gst::ClockTime::from_mseconds(value))
}

const MARK: MicGate = MicGate {
    open: true,
    sends: Sends::LouderThan { dbov: -40 },
};
const SPEECH: MicGate = MicGate {
    open: true,
    sends: Sends::Speech,
};

#[test]
fn a_closed_gate_passes_nothing_however_loud() {
    let mut judge = Judge::new(MicGate {
        open: false,
        sends: Sends::Everything,
    });
    assert!(!judge.passing_now());
    assert!(!judge.buffer(Some(0), ms(10)));
    judge.asked(MicGate::OPEN);
    assert!(judge.passing_now());
    assert!(
        judge.buffer(Some(127), ms(20)),
        "silence too, as the line sends"
    );
}

#[test]
fn sound_above_the_mark_opens_at_once_and_holds_after_it() {
    let mut judge = Judge::new(MARK);
    assert!(!judge.passing_now());
    assert!(!judge.buffer(Some(60), ms(10)), "−60 dBov is under −40");
    assert!(
        judge.buffer(Some(30), ms(20)),
        "the first loud buffer is sent"
    );
    assert!(judge.buffer(Some(60), ms(20 + 400)), "held up to 400 ms");
    assert!(!judge.buffer(Some(60), ms(20 + 410)), "then closed");
    assert!(!judge.buffer(Some(60), ms(1000)));
    assert!(judge.buffer(Some(40), ms(1010)), "−40 is at the mark: sent");
    assert!(
        !judge.buffer(Some(60), ms(5)),
        "times that start over hold nothing"
    );
}

/// The level of each 10 ms buffer of `speech` (a WAV file) mixed with pink noise `noise`
/// (its volume, `0.0` for none), as the line's first `level` measures it: `(end, level)`.
fn levels(speech: &str, speech_volume: f64, noise: f64) -> Vec<(gst::ClockTime, u8)> {
    gst::init().unwrap();
    let description = format!(
        "audiomixer name=mix output-buffer-duration=10000000 ! {caps} ! level name=measure \
         ! appsink name=out sync=false \
         filesrc location={speech} ! wavparse ! audioconvert ! audioresample \
         ! volume volume={speech_volume} ! {caps} ! mix. \
         audiotestsrc wave=pink-noise volume={noise} samplesperbuffer=480 ! {caps} ! mix.",
        caps = "audio/x-raw,format=S16LE,layout=interleaved,rate=48000,channels=2",
    );
    let graph = gst::parse::launch(&description)
        .unwrap()
        .downcast::<gst::Pipeline>()
        .unwrap();
    let measure = graph.by_name("measure").unwrap();
    measure.set_property("audio-level-meta", true);
    measure.set_property("post-messages", false);
    let sink = graph
        .by_name("out")
        .unwrap()
        .downcast::<gstreamer_app::AppSink>()
        .unwrap();
    graph.set_state(gst::State::Playing).unwrap();
    let mut levels = Vec::new();
    // The noise never ends: stop past the recording (15 s; the one measured is 13.5 s).
    let until = gst::ClockTime::from_seconds(15);
    while let Ok(sample) = sink.pull_sample() {
        let buffer = sample.buffer().unwrap();
        let end = buffer.pts().unwrap() + buffer.duration().unwrap();
        let level = buffer.meta::<AudioLevelMeta>().unwrap().level();
        levels.push((end, level));
        if end > until {
            break;
        }
    }
    graph.set_state(gst::State::Null).unwrap();
    levels
}

/// How a manual sensitivity treats speech, measured on a recording: share of speech sent,
/// how late each word's onset is sent after a pause, and how much of a noise-only stretch
/// opens it. Needs `PAPO_SPEECH_WAV` (48 kHz speech with pauses); prints a table.
#[test]
#[ignore = "a measurement on a speech recording the repository doesn't hold"]
fn sensitivity_on_speech() {
    let Ok(speech) = std::env::var("PAPO_SPEECH_WAV") else {
        panic!("set PAPO_SPEECH_WAV");
    };
    let clean = levels(&speech, 0.25, 0.0);
    // Speech: buffers louder than −55 dBov in the clean recording; an onset is speech after
    // at least 200 ms without.
    let speaking: Vec<bool> = clean.iter().map(|&(_, level)| level <= 55).collect();
    let total = speaking.iter().filter(|&&on| on).count();
    let loudest = clean.iter().map(|&(_, level)| level).min().unwrap();
    println!("speech: {total} buffers of 10 ms, loudest −{loudest} dBov");
    for noise in [0.0, 0.003, 0.01] {
        let mixed = levels(&speech, 0.25, noise);
        let quiet = levels(&speech, 0.0, noise);
        let noise_level = quiet
            .iter()
            .map(|&(_, level)| u32::from(level))
            .sum::<u32>()
            / u32::try_from(quiet.len()).unwrap();
        for threshold in [-60i8, -52, -45, -40, -35] {
            let gate = MicGate {
                open: true,
                sends: Sends::LouderThan { dbov: threshold },
            };
            let mut judge = Judge::new(gate);
            let passed: Vec<bool> = mixed
                .iter()
                .map(|&(end, level)| judge.buffer(Some(level), Some(end)))
                .collect();
            let sent = speaking
                .iter()
                .zip(&passed)
                .filter(|&(&on, &pass)| on && pass)
                .count();
            let mut lateness = Vec::new();
            let mut silent_run = 20;
            for (at, &on) in speaking.iter().enumerate() {
                if on && silent_run >= 20 {
                    let late = passed[at..]
                        .iter()
                        .zip(&speaking[at..])
                        .take_while(|&(&pass, &on)| !pass && on)
                        .count();
                    lateness.push(late * 10);
                }
                silent_run = if on { 0 } else { silent_run + 1 };
            }
            lateness.sort_unstable();
            let mut judge = Judge::new(gate);
            let opened = quiet
                .iter()
                .filter(|&&(end, level)| judge.buffer(Some(level), Some(end)))
                .count();
            println!(
                "noise −{noise_level} dBov, mark {threshold} dBov: speech sent {:.1} %, \
                 onsets {} late p50 {} ms max {} ms, noise alone opens {:.1} %",
                100.0 * sent as f64 / total as f64,
                lateness.len(),
                lateness[lateness.len() / 2],
                lateness[lateness.len() - 1],
                100.0 * opened as f64 / quiet.len() as f64,
            );
        }
    }
}

#[test]
fn a_new_mark_or_a_closed_gate_drops_what_was_heard() {
    let mut judge = Judge::new(MARK);
    assert!(judge.buffer(Some(10), ms(10)));
    judge.asked(MicGate {
        open: true,
        sends: Sends::LouderThan { dbov: -20 },
    });
    assert!(!judge.passing_now());
    assert!(
        !judge.buffer(Some(30), ms(20)),
        "under the new mark, not held"
    );
    judge.asked(MicGate {
        open: false,
        sends: Sends::LouderThan { dbov: -20 },
    });
    assert!(!judge.buffer(Some(0), ms(30)));
}

#[test]
fn speech_opens_at_once_holds_after_it_and_without_a_detector_everything_is_sent() {
    let mut judge = Judge::new(SPEECH);
    assert!(judge.passing_now(), "no detector yet: everything");
    assert!(judge.buffer(Some(127), ms(10)));
    judge.detector(true);
    assert!(!judge.passing_now(), "a new detector has heard nothing");
    assert!(!judge.buffer(Some(10), ms(20)), "loud but not speech");
    judge.speech(true);
    assert!(judge.buffer(Some(60), ms(30)), "speech, however quiet");
    judge.speech(false);
    assert!(judge.buffer(Some(60), ms(30 + 400)), "held after it");
    assert!(!judge.buffer(Some(60), ms(30 + 410)));
    judge.detector(false);
    assert!(
        judge.buffer(Some(127), ms(500)),
        "the detector gone: everything"
    );
}

#[test]
fn a_processor_renewed_mid_word_keeps_the_hold() {
    let mut judge = Judge::new(SPEECH);
    judge.detector(true);
    judge.speech(true);
    assert!(judge.buffer(Some(30), ms(100)));
    judge.detector(true);
    assert!(judge.passing_now(), "held from the last speech");
    assert!(judge.buffer(Some(30), ms(300)));
    assert!(!judge.buffer(Some(30), ms(510)), "the hold ends as before");
}

#[test]
fn only_the_open_processor_s_detector_is_heard() {
    gst::init().unwrap();
    let gate = TransmissionGate::new(SPEECH);
    let old = gst::ElementFactory::make("identity").build().unwrap();
    let open = gst::ElementFactory::make("identity").build().unwrap();
    gate.detect_with(Some(&open));
    let says = |voice: bool| {
        gst::Structure::builder(VOICE_ACTIVITY)
            .field(HAS_VOICE, voice)
            .build()
    };
    gate.voice_activity(Some(old.upcast_ref()), &says(true));
    assert!(
        !gate.lock().judge.buffer(None, ms(10)),
        "a processor gone says nothing"
    );
    gate.voice_activity(Some(open.upcast_ref()), &says(true));
    assert!(gate.lock().judge.buffer(None, ms(20)));
}
