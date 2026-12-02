//! Push to talk and voice activity's sensitivity on the negotiated microphone line (D11 D1):
//! papo-call's real send line against the loopback fixture, which logs every upstream packet
//! as it arrives (`/upstream`: arrival time, sequence number, timestamp, RFC 6464 level). The
//! microphone is a synthetic tone whose loudness the proof sets; nothing physical is opened.
//!
//! Measures, from the command reaching the lease to the fixture: a press to the first packet
//! carrying the microphone, a release to the first silent packet, the same release while the
//! engine is busy renewing the microphone's processing, and what is still sent after a close
//! (in flight, versus leaked). Checks the stream never breaks (sequence numbers and 20 ms
//! timestamps across every press), that the device opened once for all of it, and, for §9's
//! comparison, how long a hard mute's reopen takes to reach the fixture. Then the sensitivity:
//! quiet sound under the mark never opens it, a loud onset opens it, and it closes after the
//! hold. The SDK's own timing (the release delay, its fences) is proven on its paused clock.
//!
//! Run the fixture (`tests/call-sfu/run.sh`), then
//! `PAPO_CALL_PROOF_PTT=1 PAPO_CALL_PROOF_ADDRESS=http://127.0.0.1:18765 cargo run -p
//! papo-call-proof`.

use super::{FIXTURE_CHANNEL, Result, devices_proof::until, endpoint::Endpoint, login};
use gst::prelude::*;
use gstreamer as gst;
use papo_call::MediaDevices;
use papo_sdk::{AudioProcessing, CameraFacing, InitialMediaSettings, MediaCommand, MicGate};
use std::{
    io::{Read, Write},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const CLOSED: MicGate = MicGate {
    open: false,
    threshold_dbov: None,
};
/// The tone's loudness while "speaking", and while "quiet" (−13 and about −53 dBov).
const LOUD: f64 = 0.3;
const QUIET: f64 = 0.003;
/// A packet this loud or louder carries the microphone; the closed line sends 127.
const CARRIES: i64 = 100;
const PRESSES: usize = 20;
/// The loud tone's level arrives at about 13 dB below the overload point.
const LOUD_LEVEL: i64 = 20;

/// A tone microphone whose loudness the proof sets, counting how often it is opened.
struct ToneMic {
    opened: AtomicUsize,
    tone: Mutex<Option<gst::Element>>,
}

impl ToneMic {
    fn loudness(&self, volume: f64) {
        if let Some(tone) = self
            .tone
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            tone.set_property("volume", volume);
        }
    }
}

impl MediaDevices for ToneMic {
    fn microphone(&self) -> Option<gst::Element> {
        self.opened.fetch_add(1, Ordering::Relaxed);
        let tone = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property("freq", 1000.0f64)
            .property("volume", LOUD)
            .build()
            .ok()?;
        *self.tone.lock().unwrap_or_else(PoisonError::into_inner) = Some(tone.clone());
        Some(tone)
    }

    fn camera(&self, _: CameraFacing) -> Option<gst::Element> {
        None
    }

    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .ok()
    }
}

/// One upstream packet as the fixture logged it.
#[derive(Clone, Copy, Debug)]
struct Packet {
    arrived_ns: i64,
    seq: u16,
    timestamp: u32,
    level: i64,
}

impl Packet {
    fn carries(&self) -> bool {
        (0..=CARRIES).contains(&self.level)
    }
}

fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_nanos()).unwrap_or(i64::MAX)
        })
}

/// The fixture's upstream log (loopback HTTP, no client library).
fn upstream(address: &str) -> Result<Vec<Packet>> {
    let host = address.trim_start_matches("http://").trim_end_matches('/');
    let mut stream = std::net::TcpStream::connect(host)?;
    write!(stream, "GET /upstream HTTP/1.0\r\nHost: {host}\r\n\r\n")?;
    let mut body = String::new();
    stream.read_to_string(&mut body)?;
    let lines = body.split("\r\n\r\n").nth(1).ok_or("no /upstream body")?;
    lines
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let fields: Vec<i64> = line
                .split(' ')
                .map(str::parse)
                .collect::<std::result::Result<_, _>>()?;
            let [arrived_ns, seq, timestamp, level, _bytes] = fields[..] else {
                return Err(format!("bad /upstream line {line:?}").into());
            };
            Ok(Packet {
                arrived_ns,
                seq: u16::try_from(seq)?,
                timestamp: u32::try_from(timestamp)?,
                level,
            })
        })
        .collect()
}

/// Keeps the call going (its reports and events handled) for `span`.
async fn idle(client: &mut Endpoint, span: Duration) -> Result {
    let end = tokio::time::Instant::now() + span;
    while tokio::time::Instant::now() < end {
        tokio::select! {
            result = client.step() => result?,
            () = tokio::time::sleep_until(end) => {}
        }
    }
    Ok(())
}

/// Milliseconds from `from_ns` to the first packet after it that `wanted` picks.
fn first_after(packets: &[Packet], from_ns: i64, wanted: impl Fn(&Packet) -> bool) -> Option<f64> {
    packets
        .iter()
        .find(|packet| packet.arrived_ns >= from_ns && wanted(packet))
        .map(|packet| (packet.arrived_ns - from_ns) as f64 / 1e6)
}

/// Packets carrying the microphone that arrived in `[from_ns, to_ns)`.
fn carrying_between(packets: &[Packet], from_ns: i64, to_ns: i64) -> usize {
    packets
        .iter()
        .filter(|packet| packet.arrived_ns >= from_ns && packet.arrived_ns < to_ns)
        .filter(|packet| packet.carries())
        .count()
}

fn summary(name: &str, values: &mut [f64]) -> String {
    values.sort_by(f64::total_cmp);
    let at = |share: f64| values[((values.len() - 1) as f64 * share).round() as usize];
    format!(
        "{name}: n={} min {:.1} p50 {:.1} p95 {:.1} max {:.1} ms",
        values.len(),
        values[0],
        at(0.5),
        at(0.95),
        values[values.len() - 1]
    )
}

/// What arrived between a press at `press_ns` and its release at `release_ns`, until `end_ns`.
struct Cycle {
    press_ns: i64,
    release_ns: i64,
    end_ns: i64,
}

pub(super) async fn run(address: &str) -> Result {
    papo_call::init_gstreamer()?;
    let mic = Arc::new(ToneMic {
        opened: AtomicUsize::new(0),
        tone: Mutex::new(None),
    });
    let rest = login(address, "fixture", "", false).await?;
    let gateway = papo_api::gateway::Gateway::connect(&rest).await?;
    // Joined in push to talk with the microphone on: the device opens, nothing is sent. Echo
    // cancellation runs (nothing to cancel); noise suppression would take the steady tone for
    // noise.
    let settings = InitialMediaSettings {
        muted: false,
        sound_off: true,
        processing: AudioProcessing {
            echo_cancellation: true,
            noise_suppression: false,
        },
        mic_gate: CLOSED,
        ..InitialMediaSettings::default()
    };
    let mut client = Endpoint::rejoin_with(gateway, FIXTURE_CHANNEL, mic.clone(), settings).await?;
    until(&mut client, "the call", |client| Ok(client.connected)).await?;
    idle(&mut client, Duration::from_secs(2)).await?;
    let joined_ns = now_ns();
    idle(&mut client, Duration::from_secs(2)).await?;
    let packets = upstream(address)?;
    let closed = carrying_between(&packets, joined_ns, now_ns());
    if closed != 0 {
        return Err(format!("{closed} packets carried the microphone with the gate closed").into());
    }
    println!("Closed for 2 s after joining: every packet silent (127), device open");

    // Presses and releases.
    let mut cycles = Vec::new();
    for _ in 0..PRESSES {
        let press_ns = now_ns();
        client.lease.send(MediaCommand::SetMicGate(MicGate::OPEN))?;
        idle(&mut client, Duration::from_millis(400)).await?;
        let release_ns = now_ns();
        client.lease.send(MediaCommand::SetMicGate(CLOSED))?;
        idle(&mut client, Duration::from_millis(400)).await?;
        cycles.push(Cycle {
            press_ns,
            release_ns,
            end_ns: now_ns(),
        });
    }

    // Releases while the engine is busy: a processing change renews the microphone's processor
    // (it waits on the line), and the close is sent right behind it.
    let mut busy_closes = Vec::new();
    for round in 0..5 {
        client.lease.send(MediaCommand::SetMicGate(MicGate::OPEN))?;
        idle(&mut client, Duration::from_millis(300)).await?;
        client.lease.send(MediaCommand::SetAudioProcessing {
            processing: AudioProcessing {
                echo_cancellation: round % 2 == 1,
                noise_suppression: false,
            },
        })?;
        let close_ns = now_ns();
        client.lease.send(MediaCommand::SetMicGate(CLOSED))?;
        idle(&mut client, Duration::from_millis(400)).await?;
        busy_closes.push(close_ns);
    }
    let opened_while_gating = mic.opened.load(Ordering::Relaxed);

    // §9's comparison: a hard mute and unmute reopens the device and its processing.
    let mut reopens = Vec::new();
    for _ in 0..5 {
        client.lease.send(MediaCommand::SetMuted { muted: true })?;
        idle(&mut client, Duration::from_millis(400)).await?;
        let unmute_ns = now_ns();
        client.lease.send(MediaCommand::SetMicGate(MicGate::OPEN))?;
        client.lease.send(MediaCommand::SetMuted { muted: false })?;
        idle(&mut client, Duration::from_millis(600)).await?;
        client.lease.send(MediaCommand::SetMicGate(CLOSED))?;
        idle(&mut client, Duration::from_millis(200)).await?;
        reopens.push(unmute_ns);
    }

    // The capture's own delay, for comparison: the same quiet-to-loud step with everything
    // sent, so the sensitivity's onset below is only what the mark adds.
    mic.loudness(QUIET);
    client.lease.send(MediaCommand::SetMicGate(MicGate::OPEN))?;
    idle(&mut client, Duration::from_millis(500)).await?;
    let mut baseline_steps = Vec::new();
    for _ in 0..5 {
        let loud_ns = now_ns();
        mic.loudness(LOUD);
        idle(&mut client, Duration::from_millis(300)).await?;
        mic.loudness(QUIET);
        idle(&mut client, Duration::from_millis(300)).await?;
        baseline_steps.push(loud_ns);
    }

    // Voice activity with a manual sensitivity at −30 dBov.
    let mark = MicGate {
        open: true,
        threshold_dbov: Some(-30),
    };
    mic.loudness(QUIET);
    idle(&mut client, Duration::from_millis(300)).await?;
    let quiet_ns = now_ns();
    client.lease.send(MediaCommand::SetMicGate(mark))?;
    idle(&mut client, Duration::from_secs(2)).await?;
    let mut onsets = Vec::new();
    for _ in 0..5 {
        let loud_ns = now_ns();
        mic.loudness(LOUD);
        idle(&mut client, Duration::from_millis(500)).await?;
        let quiet_again_ns = now_ns();
        mic.loudness(QUIET);
        idle(&mut client, Duration::from_millis(900)).await?;
        onsets.push((loud_ns, quiet_again_ns));
    }
    client.lease.send(MediaCommand::SetMicGate(CLOSED))?;
    idle(&mut client, Duration::from_millis(300)).await?;
    let opened_total = mic.opened.load(Ordering::Relaxed);
    let packets = upstream(address)?;
    client.leave().await?;

    // Presses: when the microphone arrived, and when silence did.
    let (mut press, mut release, mut in_flight) = (Vec::new(), Vec::new(), Vec::new());
    for cycle in &cycles {
        press.push(
            first_after(&packets, cycle.press_ns, Packet::carries)
                .ok_or("a press never arrived")?,
        );
        release.push(
            first_after(&packets, cycle.release_ns, |packet| packet.level == 127)
                .ok_or("a release never arrived")?,
        );
        let silent_from = packets
            .iter()
            .find(|packet| packet.arrived_ns >= cycle.release_ns && packet.level == 127)
            .map_or(cycle.end_ns, |packet| packet.arrived_ns);
        in_flight.push(carrying_between(&packets, cycle.release_ns, silent_from) as f64);
        let leaked = carrying_between(&packets, silent_from, cycle.end_ns);
        if leaked != 0 {
            return Err(format!("{leaked} packets carried the microphone after a close").into());
        }
    }
    let mut busy = busy_closes
        .iter()
        .map(|&at| first_after(&packets, at, |packet| packet.level == 127))
        .collect::<Option<Vec<_>>>()
        .ok_or("a busy close never arrived")?;
    let mut reopened = reopens
        .iter()
        .map(|&at| first_after(&packets, at, Packet::carries))
        .collect::<Option<Vec<_>>>()
        .ok_or("an unmute never arrived")?;

    // The sensitivity: nothing under the mark, the onset at once, the close after the hold.
    let first_onset = onsets.first().map_or(now_ns(), |&(loud_ns, _)| loud_ns);
    // What was already past the valve when the mark came is in flight, as after a release.
    let marked_from = packets
        .iter()
        .find(|packet| packet.arrived_ns >= quiet_ns && packet.level == 127)
        .map_or(first_onset, |packet| packet.arrived_ns);
    let false_opens = carrying_between(&packets, marked_from, first_onset);
    if false_opens != 0 {
        return Err(format!("{false_opens} quiet packets were sent under the mark").into());
    }
    let mut baseline = baseline_steps
        .iter()
        .map(|&at| first_after(&packets, at, |packet| packet.level <= LOUD_LEVEL))
        .collect::<Option<Vec<_>>>()
        .ok_or("a loud step never arrived")?;
    let mut onset = Vec::new();
    let mut hold = Vec::new();
    for &(loud_ns, quiet_again_ns) in &onsets {
        onset.push(
            first_after(&packets, loud_ns, |packet| packet.level <= LOUD_LEVEL)
                .ok_or("an onset never arrived")?,
        );
        hold.push(
            first_after(&packets, quiet_again_ns, |packet| packet.level == 127)
                .ok_or("the hold never ended")?,
        );
    }

    // The stream from joining to leaving: no lost, repeated or shifted packet.
    let stream: Vec<&Packet> = packets
        .iter()
        .filter(|packet| packet.arrived_ns >= joined_ns)
        .collect();
    for pair in stream.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if b.seq != a.seq.wrapping_add(1) || b.timestamp != a.timestamp.wrapping_add(960) {
            return Err(format!("the stream broke between {a:?} and {b:?}").into());
        }
    }
    if opened_while_gating != 1 {
        return Err(
            format!("the microphone opened {opened_while_gating} times while gating").into(),
        );
    }

    println!(
        "Stream unbroken: {} packets, every sequence number and 20 ms timestamp in order",
        stream.len()
    );
    println!(
        "Device opened once for {PRESSES} presses and 5 busy releases; \
         {opened_total} opens with the 5 hard-mute reopens"
    );
    println!(
        "{}",
        summary("press -> microphone at the fixture", &mut press)
    );
    println!(
        "{}",
        summary("release -> silence at the fixture", &mut release)
    );
    println!(
        "{}",
        summary("packets in flight after a release", &mut in_flight)
    );
    println!(
        "{}",
        summary("release behind a processing renewal -> silence", &mut busy)
    );
    println!(
        "{}",
        summary(
            "hard-mute reopen -> microphone at the fixture",
            &mut reopened
        )
    );
    println!("Sensitivity at -30 dBov: no packet sent from the quiet tone for 2 s");
    println!(
        "{}",
        summary(
            "loud step, everything sent -> at the fixture",
            &mut baseline
        )
    );
    println!(
        "{}",
        summary("loud onset under the mark -> at the fixture", &mut onset)
    );
    println!(
        "{}",
        summary("quiet again -> silence (hold 400 ms)", &mut hold)
    );
    Ok(())
}
