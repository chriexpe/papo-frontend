//! Voice activity's automatic sensitivity on the negotiated line, the push-to-talk proof's last
//! part (`ptt_proof.rs`): the capture's own processor detects speech (`webrtcdsp`) and the
//! valve follows it. Steady noise alone must send nothing; a speech recording, played into the
//! call in real time, must be sent while it speaks and hold back its long pauses. Runs only
//! with `PAPO_CALL_PROOF_SPEECH` naming a 48 kHz stereo 16-bit WAV of speech with pauses. Runs
//! as a call does by default: echo cancellation and noise suppression on, the call's sound on.

use super::{
    Result,
    endpoint::Endpoint,
    proof_mic::{ProofMic, wav_samples},
    ptt_proof::idle,
    upstream_log::{Packet, carrying_between, now_ns, upstream},
};
use papo_sdk::{AudioProcessing, MediaCommand, MicGate, NoiseSuppressionLevel, Sends};
use std::{path::PathBuf, sync::atomic::Ordering, time::Duration};

const SPEECH: MicGate = MicGate {
    open: true,
    sends: Sends::Speech,
};
/// 20 ms of the recording: one packet's worth.
const FRAME_SAMPLES: usize = 960 * 2;
/// A frame louder than this (dBov) is speech in the recording; quieter, a pause.
const SPOKEN_DBOV: f64 = -50.0;
/// A pause this long or longer must be held back after the hold.
const LONG_PAUSE_FRAMES: usize = 50;
/// What the valve may keep sending after speech stops (its 400 ms hold, and the packets in
/// flight), in frames.
const AFTER_SPEECH_FRAMES: usize = 30;

/// Runs the part, returning what it measured; says it was not run without a recording.
pub(super) async fn run(
    client: &mut Endpoint,
    mic: &ProofMic,
    address: &str,
) -> Result<Vec<String>> {
    let Some(path) = std::env::var_os("PAPO_CALL_PROOF_SPEECH").map(PathBuf::from) else {
        return Ok(vec![
            "Automatic sensitivity on the line: not run (PAPO_CALL_PROOF_SPEECH unset)".into(),
        ]);
    };
    let samples = wav_samples(&path).ok_or("the speech recording couldn't be read")?;

    // Echo cancellation and noise suppression on, the call's sound on: as calls ran when the
    // detector was measured, noise suppression at Moderate (calls now default to Low).
    client.lease.send(MediaCommand::SetAudioProcessing {
        processing: AudioProcessing {
            noise_suppression_level: NoiseSuppressionLevel::Moderate,
            ..AudioProcessing::default()
        },
    })?;
    client
        .lease
        .send(MediaCommand::SetSoundOff { off: false })?;
    // Steady noise alone, at about −45 dBov.
    mic.wave("pink-noise");
    mic.loudness(0.03);
    client.lease.send(MediaCommand::SetMicGate(SPEECH))?;
    idle(client, Duration::from_millis(500)).await?;
    let noise_from = now_ns();
    idle(client, Duration::from_secs(3)).await?;
    let noise_to = now_ns();

    // The recording, through a microphone opened anew.
    mic.speak(path);
    client.lease.send(MediaCommand::SetMuted { muted: true })?;
    idle(client, Duration::from_millis(300)).await?;
    client.lease.send(MediaCommand::SetMuted { muted: false })?;
    let seconds = samples.len() / (48_000 * 2) + 2;
    idle(client, Duration::from_secs(seconds as u64)).await?;
    let packets = upstream(address)?;

    let silent_from = packets
        .iter()
        .find(|packet| packet.arrived_ns >= noise_from && packet.level == 127)
        .map_or(noise_to, |packet| packet.arrived_ns);
    let noise_sent = carrying_between(&packets, silent_from, noise_to);
    if noise_sent != 0 {
        return Err(format!("{noise_sent} packets of noise alone were sent").into());
    }

    let started = mic.speech_started_ns.load(Ordering::Acquire);
    let spoken: Vec<bool> = samples
        .chunks(FRAME_SAMPLES)
        .map(|frame| dbov(frame) > SPOKEN_DBOV)
        .collect();
    // The recording's packets from when it started, aligned to its frames where they agree
    // best (within 300 ms): the line's own delay, whatever the valve does at the edges.
    let from: Vec<&Packet> = packets
        .iter()
        .filter(|packet| packet.arrived_ns >= started)
        .collect();
    let agreement = |offset: usize| {
        spoken
            .iter()
            .zip(from.iter().skip(offset))
            .filter(|&(&on, packet)| on == packet.carries())
            .count()
    };
    let offset = (0..=15)
        .max_by_key(|&offset| agreement(offset))
        .unwrap_or(0);
    let sent: Vec<&Packet> = from.into_iter().skip(offset).collect();
    let (mut spoken_frames, mut spoken_sent, mut pause_frames, mut pause_sent) = (0, 0, 0, 0);
    let mut quiet_run = 0;
    for (index, &on) in spoken.iter().enumerate() {
        let Some(packet) = sent.get(index) else {
            break;
        };
        quiet_run = if on { 0 } else { quiet_run + 1 };
        if on {
            spoken_frames += 1;
            spoken_sent += usize::from(packet.carries());
        } else if quiet_run > AFTER_SPEECH_FRAMES && pause_continues(&spoken, index) {
            pause_frames += 1;
            pause_sent += usize::from(packet.carries());
        }
    }
    let share = |part: usize, whole: usize| 100.0 * part as f64 / whole.max(1) as f64;
    if pause_sent * 20 > pause_frames {
        return Err(
            format!("{pause_sent} of {pause_frames} packets in long pauses were sent").into(),
        );
    }
    Ok(vec![
        "Automatic sensitivity, steady noise alone (about -45 dBov) for 3 s: nothing sent".into(),
        format!(
            "Automatic sensitivity, speech recording: {:.1} % of {spoken_frames} spoken frames sent; \
             {pause_sent} of {pause_frames} frames deep in long pauses sent",
            share(spoken_sent, spoken_frames)
        ),
    ])
}

/// The level of `frame` in dBov.
fn dbov(frame: &[i16]) -> f64 {
    let power = frame
        .iter()
        .map(|&sample| f64::from(sample).powi(2))
        .sum::<f64>()
        / frame.len().max(1) as f64;
    10.0 * (power.max(1.0) / f64::from(i16::MAX).powi(2)).log10()
}

/// Whether the pause at `index` goes on to be a long one (it isn't the tail before speech).
fn pause_continues(spoken: &[bool], index: usize) -> bool {
    let start = spoken[..index]
        .iter()
        .rposition(|&on| on)
        .map_or(0, |at| at + 1);
    let end = spoken[index..]
        .iter()
        .position(|&on| on)
        .map_or(spoken.len(), |at| index + at);
    end - start >= LONG_PAUSE_FRAMES && end - index > 5
}
