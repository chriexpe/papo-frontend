//! Device choice in a negotiated call on a real PipeWire session, with virtual devices only: tone
//! sources at distinct levels stand for microphones, null sinks for speakers, and the proof's own
//! "system default" is virtual too, so no physical microphone is ever opened. The fixture reports
//! the RFC 6464 level of what arrives upstream, which tells which microphone is sent. The call's
//! sound is off throughout: when PipeWire moves the output off a removed sink, only silence moves.
//!
//! Needs `pw-cli` and `gst-launch-1.0` with the PipeWire and PulseAudio plugins. The virtual nodes
//! (`virtual_devices.rs`) are removed on exit; a crashed run leaves at most `papo-proof-*` nodes.

use super::{
    FIXTURE_CHANNEL, Result,
    endpoint::Endpoint,
    login,
    virtual_devices::{NullSink, ProofDefaults, ToneSource, Watched, links_to},
};
use papo_call::{DeviceCatalog, SelectedDevices};
use papo_sdk::{
    AudioDeviceKind, AudioProcessing, FallbackReason, InitialMediaSettings, LocalVolumes,
    MediaCommand,
};

/// A device that was in use in the call went away.
const DISCONNECTED: Option<FallbackReason> = Some(FallbackReason::Disconnected);
use std::{
    io::{Read, Write},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// The RFC 6464 level (−dBov) a tone at `volume` reaches the fixture with: `level` measures RMS,
/// a sine's RMS is its peak less 3 dB.
fn expected_level(volume: f64) -> i64 {
    (-(20.0 * volume.log10()) + 3.01).round() as i64
}

/// The fixture's latest upstream level, from its `/stats` (loopback HTTP, no client library).
pub(super) fn upstream_level(address: &str) -> Result<i64> {
    let host = address.trim_start_matches("http://").trim_end_matches('/');
    let mut stream = std::net::TcpStream::connect(host)?;
    write!(
        stream,
        "GET /stats HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )?;
    let mut body = String::new();
    stream.read_to_string(&mut body)?;
    let value = body
        .split("\"audio_level\":")
        .nth(1)
        .ok_or("no audio_level in /stats")?;
    let digits: String = value
        .chars()
        .take_while(|c| *c == '-' || c.is_ascii_digit())
        .collect();
    Ok(digits.parse()?)
}

/// Steps the call until `check` holds; fails after 5 s. Returns how long it took.
pub(super) async fn until(
    client: &mut Endpoint,
    what: &str,
    mut check: impl FnMut(&Endpoint) -> Result<bool>,
) -> Result<Duration> {
    let start = Instant::now();
    while !check(client)? {
        if start.elapsed() > Duration::from_secs(5) {
            return Err(format!("timed out waiting for {what}").into());
        }
        tokio::select! {
            result = client.step() => result?,
            () = tokio::time::sleep(Duration::from_millis(10)) => {}
        }
    }
    Ok(start.elapsed())
}

pub(super) async fn run(address: &str) -> Result {
    papo_call::init_gstreamer()?;
    let (a_vol, b_vol, default_vol) = (0.5, 0.05, 0.15);
    let (a_level, b_level, default_level) = (
        expected_level(a_vol),
        expected_level(b_vol),
        expected_level(default_vol),
    );
    let _default_mic = ToneSource::start("papo-proof-default-mic", 300, default_vol)?;
    let _default_speaker = NullSink::create("papo-proof-default-speaker")?;
    let _mic_a = ToneSource::start("papo-proof-mic-a", 440, a_vol)?;
    let mut mic_b = ToneSource::start("papo-proof-mic-b", 880, b_vol)?;
    let speaker_1 = NullSink::create("papo-proof-speaker-1")?;
    let _speaker_2 = NullSink::create("papo-proof-speaker-2")?;

    let devices = Arc::new(Watched {
        inner: SelectedDevices::with_defaults(DeviceCatalog::start()?, Arc::new(ProofDefaults)),
        speaker: Mutex::default(),
    });
    let listed_at = Instant::now();
    while !(devices.listed(AudioDeviceKind::Microphone, "papo-proof-mic-b")
        && devices.listed(AudioDeviceKind::Speaker, "papo-proof-speaker-2"))
    {
        if listed_at.elapsed() > Duration::from_secs(5) {
            return Err("the virtual devices never reached the catalog".into());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    devices.choose(AudioDeviceKind::Microphone, "papo-proof-mic-a");
    devices.choose(AudioDeviceKind::Speaker, "papo-proof-speaker-1");

    let rest = login(address, "fixture", "", false).await?;
    let gateway = papo_api::gateway::Gateway::connect(&rest).await?;
    // The tones' levels are what tells the microphones apart: nothing may process them.
    let settings = InitialMediaSettings {
        sound_off: true,
        processing: AudioProcessing::OFF,
        ..InitialMediaSettings::default()
    };
    let mut client =
        Endpoint::rejoin_with(gateway, FIXTURE_CHANNEL, devices.clone(), settings).await?;
    until(&mut client, "the call", |client| Ok(client.connected)).await?;
    let on = |name: &'static str| {
        let devices = Arc::clone(&devices);
        move |_: &Endpoint| Ok(devices.speaker_device().as_deref() == Some(name))
    };
    let level_is = |level: i64| move |_: &Endpoint| Ok(upstream_level(address)? == level);
    until(&mut client, "speaker 1", on("papo-proof-speaker-1")).await?;
    client.mute(false).await?;
    until(&mut client, "mic A upstream", level_is(a_level)).await?;
    println!("Joined with the choice: mic A at -{a_level} dBov upstream, speaker 1");

    // Input volume is the gain before anything is sent: 50 % is 6 dB down upstream.
    client.lease.send(MediaCommand::SetVolumes {
        volumes: LocalVolumes::new(50, 100),
    })?;
    until(&mut client, "mic A at half volume", level_is(a_level + 6)).await?;
    client.lease.send(MediaCommand::SetVolumes {
        volumes: LocalVolumes::default(),
    })?;
    until(&mut client, "mic A at full volume", level_is(a_level)).await?;
    println!("Input volume 50 %: mic A at -{} dBov upstream", a_level + 6);

    devices.choose(AudioDeviceKind::Microphone, "papo-proof-mic-b");
    client.lease.send(MediaCommand::DevicesChanged)?;
    let took = until(&mut client, "mic B upstream", level_is(b_level)).await?;
    println!("Mic A → B: B upstream after {took:?}");

    let unplugged = Instant::now();
    mic_b.unplug();
    let fallback = until(&mut client, "the microphone fallback", |client| {
        Ok(client.fallback(AudioDeviceKind::Microphone) == Some(DISCONNECTED))
    })
    .await?;
    until(&mut client, "the default upstream", level_is(default_level)).await?;
    let live = unplugged.elapsed();
    let unlisted = {
        let devices = Arc::clone(&devices);
        until(&mut client, "mic B unlisted", move |_| {
            Ok(!devices.listed(AudioDeviceKind::Microphone, "papo-proof-mic-b"))
        })
        .await?
    };
    client.lease.send(MediaCommand::DevicesChanged)?;
    println!(
        "Mic B unplugged: fallback reported after {fallback:?}, the default upstream after \
         {live:?}, unlisted after {unlisted:?}"
    );

    let replugged = Instant::now();
    let _mic_b = ToneSource::start("papo-proof-mic-b", 880, b_vol)?;
    {
        let devices = Arc::clone(&devices);
        until(&mut client, "mic B listed again", move |_| {
            Ok(devices.listed(AudioDeviceKind::Microphone, "papo-proof-mic-b"))
        })
        .await?;
    }
    client.lease.send(MediaCommand::DevicesChanged)?;
    until(&mut client, "the fallback ending", |client| {
        Ok(client.fallback(AudioDeviceKind::Microphone) == Some(None))
    })
    .await?;
    until(&mut client, "mic B upstream again", level_is(b_level)).await?;
    println!("Mic B replugged: back on B after {:?}", replugged.elapsed());

    let removed = Instant::now();
    speaker_1.destroy();
    {
        let devices = Arc::clone(&devices);
        until(&mut client, "speaker 1 unlisted", move |_| {
            Ok(!devices.listed(AudioDeviceKind::Speaker, "papo-proof-speaker-1"))
        })
        .await?;
    }
    client.lease.send(MediaCommand::DevicesChanged)?;
    until(&mut client, "the speaker fallback", |client| {
        Ok(client.fallback(AudioDeviceKind::Speaker) == Some(DISCONNECTED))
    })
    .await?;
    until(
        &mut client,
        "the default speaker",
        on("papo-proof-default-speaker"),
    )
    .await?;
    println!(
        "Speaker 1 removed: on the default after {:?}",
        removed.elapsed()
    );

    let _speaker_1 = NullSink::create("papo-proof-speaker-1")?;
    {
        let devices = Arc::clone(&devices);
        until(&mut client, "speaker 1 listed again", move |_| {
            Ok(devices.listed(AudioDeviceKind::Speaker, "papo-proof-speaker-1"))
        })
        .await?;
    }
    client.lease.send(MediaCommand::DevicesChanged)?;
    until(&mut client, "speaker 1 again", on("papo-proof-speaker-1")).await?;
    if client.fallback(AudioDeviceKind::Speaker) != Some(None) {
        return Err("the speaker fallback did not end".into());
    }

    let switch = Instant::now();
    devices.choose(AudioDeviceKind::Speaker, "papo-proof-speaker-2");
    client.lease.send(MediaCommand::DevicesChanged)?;
    until(&mut client, "speaker 2", on("papo-proof-speaker-2")).await?;
    println!("Speaker 1 → 2 after {:?}", switch.elapsed());
    until(
        &mut client,
        "mic B unchanged by the speaker switch",
        level_is(b_level),
    )
    .await?;

    client.leave().await?;
    println!(
        "PipeWire devices: choice at join, mic and speaker switch, unplug fallback and replug \
         return in a negotiated call; no physical microphone opened, the output silent"
    );
    Ok(())
}

/// 100 negotiated calls on chosen virtual devices, each joined unmuted and left: threads, file
/// descriptors and PipeWire links must not grow, and nothing stays linked after a leave.
pub(super) async fn plateau(address: &str) -> Result {
    fn count(path: &str) -> Result<usize> {
        Ok(std::fs::read_dir(path)?.count())
    }
    papo_call::init_gstreamer()?;
    let _mic = ToneSource::start("papo-proof-plateau-mic", 440, 0.5)?;
    let _speaker = NullSink::create("papo-proof-plateau-speaker")?;
    let _default_mic = ToneSource::start("papo-proof-default-mic", 300, 0.15)?;
    let _default_speaker = NullSink::create("papo-proof-default-speaker")?;
    let devices = Arc::new(Watched {
        inner: SelectedDevices::with_defaults(DeviceCatalog::start()?, Arc::new(ProofDefaults)),
        speaker: Mutex::default(),
    });
    let listed_at = Instant::now();
    while !(devices.listed(AudioDeviceKind::Microphone, "papo-proof-plateau-mic")
        && devices.listed(AudioDeviceKind::Speaker, "papo-proof-plateau-speaker"))
    {
        if listed_at.elapsed() > Duration::from_secs(5) {
            return Err("the virtual devices never reached the catalog".into());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    devices.choose(AudioDeviceKind::Microphone, "papo-proof-plateau-mic");
    devices.choose(AudioDeviceKind::Speaker, "papo-proof-plateau-speaker");
    let rest = login(address, "fixture", "", false).await?;
    let mut gateway = papo_api::gateway::Gateway::connect(&rest).await?;
    // Processing as it ships, so its elements are in every call too.
    let settings = InitialMediaSettings {
        sound_off: true,
        ..InitialMediaSettings::default()
    };
    let mut samples = Vec::new();
    let mut lingering = 0;
    for cycle in 0..110 {
        let mut client =
            Endpoint::rejoin_with(gateway, FIXTURE_CHANNEL, devices.clone(), settings).await?;
        until(&mut client, "the call", |client| Ok(client.connected)).await?;
        client.mute(false).await?;
        until(&mut client, "the chosen devices in use", |_| {
            Ok(links_to("papo-proof-plateau-mic")? > 0
                && links_to("papo-proof-plateau-speaker")? > 0)
        })
        .await?;
        gateway = client.leave_open().await?;
        lingering += links_to("papo-proof-plateau-mic")? + links_to("papo-proof-plateau-speaker")?;
        if cycle >= 10 {
            samples.push((count("/proc/self/task")?, count("/proc/self/fd")?));
        }
    }
    gateway.close().await?;
    let (first_threads, first_fds) = samples[0];
    let (last_threads, last_fds) = samples[samples.len() - 1];
    let max_threads = samples.iter().map(|s| s.0).max().ok_or("no samples")?;
    let max_fds = samples.iter().map(|s| s.1).max().ok_or("no samples")?;
    println!(
        "100 calls on chosen PipeWire devices: threads {first_threads} → {last_threads} (peak \
         {max_threads}), FDs {first_fds} → {last_fds} (peak {max_fds}), links left after a leave: \
         {lingering}"
    );
    if lingering > 0 {
        return Err("a leave left a PipeWire link behind".into());
    }
    if !(last_threads <= first_threads + 2 && last_fds <= first_fds + 2)
        || !(max_threads <= first_threads + 6 && max_fds <= first_fds + 6)
    {
        return Err("threads or file descriptors grew across calls".into());
    }
    Ok(())
}
