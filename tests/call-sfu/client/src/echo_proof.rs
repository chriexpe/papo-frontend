//! Echo cancellation and noise suppression in a negotiated call, measured where it counts: the
//! RFC 6464 level of what reaches the fixture, which the engine takes after processing. The
//! fixture's far end speaks (`-far-speech`) and the room (`echo_room.rs`) returns what the call
//! plays to its microphone, so nothing is played or captured on the host.
//!
//! Levels are sampled every 20 ms. Speech comes and goes, so a window is summed up by its
//! loudest tenth (the 90th percentile in dBov); noise by its median.

use super::{
    FIXTURE_CHANNEL, Result,
    devices_proof::{until, upstream_level},
    echo_room::{EchoPath, Room},
    endpoint::Endpoint,
    login,
};
use papo_sdk::{AudioProcessing, InitialMediaSettings, MediaCommand, NoiseSuppressionLevel};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

// The level the proof was measured at.
const ECHO_ONLY: AudioProcessing = AudioProcessing {
    echo_cancellation: true,
    noise_suppression: false,
    noise_suppression_level: NoiseSuppressionLevel::Moderate,
};
const NOISE_ONLY: AudioProcessing = AudioProcessing {
    echo_cancellation: false,
    noise_suppression: true,
    noise_suppression_level: NoiseSuppressionLevel::Moderate,
};

/// Upstream levels in dBov (`0` loudest, `-127` silence), each with when it was read.
struct Levels(Vec<(Duration, f64)>);

impl Levels {
    /// The `percentile` of the levels read from `from` to `to` after the start.
    fn percentile(&self, from_ms: u64, to_ms: u64, percentile: f64) -> f64 {
        let (from, to) = (Duration::from_millis(from_ms), Duration::from_millis(to_ms));
        let mut window: Vec<f64> = self
            .0
            .iter()
            .filter(|(at, _)| (from..to).contains(at))
            .map(|(_, level)| *level)
            .collect();
        if window.is_empty() {
            return f64::NAN;
        }
        window.sort_by(f64::total_cmp);
        let rank = ((window.len() - 1) as f64 * percentile).round() as usize;
        window[rank]
    }

    fn loud(&self, from_ms: u64, to_ms: u64) -> f64 {
        self.percentile(from_ms, to_ms, 0.9)
    }

    fn loudest(&self, from_ms: u64, to_ms: u64) -> f64 {
        self.percentile(from_ms, to_ms, 1.0)
    }

    fn median(&self, from_ms: u64, to_ms: u64) -> f64 {
        self.percentile(from_ms, to_ms, 0.5)
    }
}

/// Steps the call for `duration`, reading the upstream level every 20 ms.
async fn record(client: &mut Endpoint, address: &str, duration: Duration) -> Result<Levels> {
    let start = Instant::now();
    let mut levels = Vec::new();
    let mut next = start;
    while start.elapsed() < duration {
        if Instant::now() >= next {
            levels.push((start.elapsed(), -(upstream_level(address)? as f64)));
            next += Duration::from_millis(20);
        }
        tokio::select! {
            result = client.step() => result?,
            () = tokio::time::sleep(Duration::from_millis(5)) => {}
        }
    }
    Ok(Levels(levels))
}

/// Waits for the next report of an open microphone after `opened` of them, then 60 ms for what a
/// replaced processor still had in flight. Callers send only commands that open the microphone
/// or give it a fresh processor.
async fn new_capture(client: &mut Endpoint, opened: u32) -> Result {
    until(client, "the microphone again", |client| {
        Ok(client.active_reports > opened)
    })
    .await?;
    let in_flight = Instant::now();
    while in_flight.elapsed() < Duration::from_millis(60) {
        tokio::select! {
            result = client.step() => result?,
            () = tokio::time::sleep(Duration::from_millis(5)) => {}
        }
    }
    Ok(())
}

/// Switches processing, which gives the open microphone a fresh processor, and waits for it.
async fn process(client: &mut Endpoint, processing: AudioProcessing) -> Result {
    let opened = client.active_reports;
    client
        .lease
        .send(MediaCommand::SetAudioProcessing { processing })?;
    new_capture(client, opened).await
}

/// The echo reduction from `raw` (unprocessed) to `processed`, in dB, for each window.
fn reductions(raw: f64, processed: &Levels, windows: &[(u64, u64)]) -> String {
    let values: Vec<String> = windows
        .iter()
        .map(|&(from, to)| format!("{:.0} dB", raw - processed.loud(from, to)))
        .collect();
    values.join(", ")
}

pub(super) async fn run(address: &str) -> Result {
    if !fixture_far_speech(address)? {
        return Err(
            "the echo proof needs broadband speech, not a periodic sine tone: start the fixture \
             with `tests/call-sfu/run.sh -far-speech`"
                .into(),
        );
    }
    papo_call::init_gstreamer()?;
    if !papo_call::audio_processing_available() {
        return Err("webrtcdsp is not installed: echo cancellation can't be measured".into());
    }
    // A loudspeaker 60 ms of travel and 6 dB away.
    let room = Arc::new(Room::new(EchoPath {
        delay_ms: 60,
        gain: 0.5,
    }));
    let rest = login(address, "fixture", "", false).await?;
    let gateway = papo_api::gateway::Gateway::connect(&rest).await?;
    let settings = InitialMediaSettings {
        processing: AudioProcessing::OFF,
        ..InitialMediaSettings::default()
    };
    let mut client =
        Endpoint::rejoin_with(gateway, FIXTURE_CHANNEL, room.clone(), settings).await?;
    until(&mut client, "the call", |client| Ok(client.connected)).await?;
    let opened = client.active_reports;
    client.mute(false).await?;
    new_capture(&mut client, opened).await?;
    // The far end's speech reaches the room once the call's sound is flowing.
    until(&mut client, "the echo upstream", |_| {
        Ok(upstream_level(address)? < 100)
    })
    .await?;

    let echo = record(&mut client, address, Duration::from_secs(6))
        .await?
        .loud(0, 6_000);
    println!("Echo reaching the microphone, unprocessed: {echo:.0} dBov (loudest tenth)");

    let windows = [
        (0, 500),
        (500, 1_000),
        (1_000, 3_000),
        (3_000, 8_000),
        (8_000, 12_000),
    ];
    process(&mut client, ECHO_ONLY).await?;
    let fresh = record(&mut client, address, Duration::from_secs(12)).await?;
    println!(
        "Echo cancellation from a fresh start: loudest in the first second {:.0} dBov; reduction \
         by window (0–0.5, 0.5–1, 1–3, 3–8, 8–12 s): {}",
        fresh.loudest(0, 1_000),
        reductions(echo, &fresh, &windows)
    );
    let settled = echo - fresh.loud(3_000, 12_000);

    client.mute(true).await?;
    record(&mut client, address, Duration::from_secs(3)).await?;
    let opened = client.active_reports;
    client.mute(false).await?;
    new_capture(&mut client, opened).await?;
    let unmuted = record(&mut client, address, Duration::from_secs(3)).await?;
    println!(
        "After a 3 s mute: loudest in the first second {:.0} dBov; reduction (0–0.5, 0.5–1, \
         1–3 s): {}",
        unmuted.loudest(0, 1_000),
        reductions(echo, &unmuted, &windows[..3])
    );

    // Another loudspeaker, farther: the processor's estimate of the delay has to move.
    room.choose_speaker(EchoPath {
        delay_ms: 150,
        gain: 0.5,
    });
    client.lease.send(MediaCommand::DevicesChanged)?;
    let switched = record(&mut client, address, Duration::from_secs(8)).await?;
    println!(
        "After a speaker switch (60 → 150 ms): loudest in the first second {:.0} dBov; reduction \
         (0–0.5, 0.5–1, 1–3, 3–8 s): {}",
        switched.loudest(0, 1_000),
        reductions(echo, &switched, &windows[..4])
    );

    // Without echo cancellation the room's speech stands for a near-end talker.
    process(&mut client, AudioProcessing::OFF).await?;
    let speech_plain = record(&mut client, address, Duration::from_secs(8))
        .await?
        .loud(0, 8_000);
    process(&mut client, NOISE_ONLY).await?;
    let speech_suppressed = record(&mut client, address, Duration::from_secs(8))
        .await?
        .loud(0, 8_000);
    println!(
        "Clean speech, loudest tenth: unprocessed {speech_plain:.0} dBov, noise suppression \
         {speech_suppressed:.0} dBov"
    );

    // Steady noise at the microphone, alone (the call's sound off, so nothing echoes), then
    // under the speech.
    room.set_noise(0.02);
    client.lease.send(MediaCommand::SetSoundOff { off: true })?;
    process(&mut client, AudioProcessing::OFF).await?;
    let noise = record(&mut client, address, Duration::from_secs(3))
        .await?
        .median(500, 3_000);
    process(&mut client, NOISE_ONLY).await?;
    let quietened = record(&mut client, address, Duration::from_secs(6)).await?;
    println!(
        "Steady pink noise: unprocessed {noise:.0} dBov; noise suppression {:.0} (0.5–2 s), \
         {:.0} (2–6 s)",
        quietened.median(500, 2_000),
        quietened.median(2_000, 6_000)
    );
    let suppression = noise - quietened.median(2_000, 6_000);

    client
        .lease
        .send(MediaCommand::SetSoundOff { off: false })?;
    let speech = |levels: &Levels| {
        (
            levels.loud(1_000, 8_000),
            levels.percentile(1_000, 8_000, 0.1),
        )
    };
    let (over_noise, pauses) = speech(&record(&mut client, address, Duration::from_secs(8)).await?);
    process(&mut client, AudioProcessing::OFF).await?;
    let (over_noise_plain, pauses_plain) =
        speech(&record(&mut client, address, Duration::from_secs(8)).await?);
    println!(
        "Speech over the noise, loudest / quietest tenth: unprocessed {over_noise_plain:.0} / \
         {pauses_plain:.0} dBov, noise suppression {over_noise:.0} / {pauses:.0} dBov"
    );
    client.leave().await?;

    if settled < 20.0 {
        return Err(format!("echo cancellation reduced the echo by only {settled:.0} dB").into());
    }
    if suppression < 6.0 {
        return Err(
            format!("noise suppression reduced the noise by only {suppression:.0} dB").into(),
        );
    }
    Ok(())
}

fn fixture_far_speech(address: &str) -> Result<bool> {
    use std::io::{Read, Write};
    let host = address.trim_start_matches("http://").trim_end_matches('/');
    let mut stream = std::net::TcpStream::connect(host)?;
    write!(
        stream,
        "GET /stats HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )?;
    let mut body = String::new();
    stream.read_to_string(&mut body)?;
    Ok(body.contains("\"far_speech\":true"))
}
