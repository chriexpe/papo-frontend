//! The camera's bandwidth adaptation through the real backend, run inside
//! `tests/call-sfu/impaired-backend.sh` with a shaping schedule. The publisher sends papo-call's
//! busy 720p synthetic camera to a receiver for `seconds`; every second the proof prints what the
//! receiver decoded (frames, size, freezes) and how long the publisher's voice went unheard, while
//! papo-call logs each estimate and each camera target on the same clock. It fails if the
//! publisher's voice goes unheard for longer than [`LONGEST_SILENCE`], if the publisher makes an
//! offer after its first publication (adaptation never renegotiates), or if the receiver decodes
//! nothing over the last seconds (the camera came back once the link did).

use super::{Result, backend_room, drive, endpoint::Endpoint, endpoint::SYNTHETIC_HD, tone};
use papo_call::{CpuVideoDestination, synthetic_frame_number};
use papo_sdk::{CameraTransmission, SendAdaptation, VideoKind};
use std::time::Duration;
use tokio::time::Instant;

const PUBLISHER_TONE_HZ: f64 = 520.0;
/// The longest the publisher's voice may go unheard at the receiver.
const LONGEST_SILENCE: Duration = Duration::from_millis(500);
/// A gap between decoded frames longer than this is a freeze.
const FREEZE: Duration = Duration::from_millis(500);
/// The receiver must decode the camera again within the run's last seconds.
const RECOVERED_WITHIN: Duration = Duration::from_secs(10);

pub(super) async fn run(address: &str, password: &str, seconds: u64) -> Result {
    let (a, b, owner, channel) = backend_room(address, password).await?;
    let mut publisher = Endpoint::join(&a, &channel, PUBLISHER_TONE_HZ, SYNTHETIC_HD).await?;
    let mut receiver = Endpoint::join(&b, &channel, 760.0, "green").await?;
    while !publisher.connected || !receiver.connected {
        drive(&mut publisher, &mut receiver).await?;
    }
    publisher.mute(false).await?;
    publisher.camera(true).await?;
    let limit = Instant::now() + Duration::from_secs(10);
    while receiver.cameras_on.get(&owner) != Some(&true) {
        if Instant::now() > limit {
            return Err("the camera was never announced".into());
        }
        drive(&mut publisher, &mut receiver).await?;
    }
    receiver.interest(owner, VideoKind::Camera, true).await?;
    let offers = publisher.offers;
    eprintln!("adaptation: camera published, {offers} offers; running {seconds} s");

    let started = Instant::now();
    let end = started + Duration::from_secs(seconds);
    let mut second = started + Duration::from_secs(1);
    let (mut heard_at, mut longest_silence) = (None::<Instant>, Duration::ZERO);
    let (mut last_frame_at, mut longest_freeze) = (None::<Instant>, Duration::ZERO);
    let (mut frames, mut freezes, mut size, mut out_of_order) = (0u32, 0u32, (0, 0), 0u32);
    let (mut suspensions, mut suspended_since) = (0u32, None::<Instant>);
    let mut suspended_for = Duration::ZERO;
    let mut last_number = None::<u16>;
    let mut last_decoded = None::<Instant>;
    let first_memory = memory();
    let mut peak_memory = first_memory;
    while Instant::now() < end {
        drive(&mut publisher, &mut receiver).await?;
        let now = Instant::now();
        while let Ok(samples) = receiver.pcm.try_recv() {
            if tone(&samples, PUBLISHER_TONE_HZ) > 100.0 {
                if let Some(before) = heard_at {
                    longest_silence = longest_silence.max(now - before);
                }
                heard_at = Some(now);
            }
        }
        let decoded = receiver
            .video
            .get(&(owner, VideoKind::Camera))
            .and_then(|destination| CpuVideoDestination::take(destination));
        let suspended =
            publisher.camera_transmission == Some(CameraTransmission::SuspendedForBandwidth);
        match (suspended, suspended_since) {
            (true, None) => {
                suspensions += 1;
                suspended_since = Some(now);
            }
            (false, Some(since)) => {
                suspended_for += now - since;
                suspended_since = None;
                // The gap that ends here was the suspension, not a freeze.
                last_frame_at = None;
            }
            _ => {}
        }
        if let Some(frame) = decoded {
            frames += 1;
            size = (frame.width_px, frame.height_px);
            if let (Some(before), None) = (last_frame_at, suspended_since) {
                let gap = now - before;
                if gap > FREEZE {
                    freezes += 1;
                    longest_freeze = longest_freeze.max(gap);
                }
            }
            last_frame_at = Some(now);
            last_decoded = Some(now);
            let number = synthetic_frame_number(&frame);
            if let (Some(number), Some(last)) = (number, last_number)
                && number.wrapping_sub(last) >= 1000
            {
                out_of_order += 1;
            }
            last_number = number.or(last_number);
        }
        if now >= second {
            let (rss, vram) = memory();
            peak_memory = (peak_memory.0.max(rss), peak_memory.1.max(vram));
            eprintln!(
                "adaptation: t={:5.1}s window: publisher {}, receiver {}",
                (now - started).as_secs_f64(),
                metrics_line(publisher.connection_metrics),
                metrics_line(receiver.connection_metrics),
            );
            eprintln!(
                "adaptation: t={:5.1}s decoded {frames:2} fps at {}x{}{}, freezes {freezes} (longest {} ms), voice gap {} ms, offers {}, RSS {rss} MiB, VRAM {vram} MiB",
                (now - started).as_secs_f64(),
                size.0,
                size.1,
                if suspended { " (suspended)" } else { "" },
                longest_freeze.as_millis(),
                heard_at.map_or(0, |at| (now - at).as_millis()),
                publisher.offers,
            );
            frames = 0;
            second += Duration::from_secs(1);
        }
    }
    if let Some(since) = suspended_since {
        suspended_for += Instant::now() - since;
    }
    let recovered = last_decoded.is_some_and(|at| end - at < RECOVERED_WITHIN);
    let adaptation = publisher.send_adaptation;
    let offers_after = publisher.offers;
    let last_memory = memory();
    println!(
        "adaptation: memory (RSS, VRAM) MiB: start {first_memory:?}, peak {peak_memory:?}, end {last_memory:?}"
    );
    #[cfg(feature = "telemetry")]
    {
        let sent = papo_call::telemetry::sent_rtp();
        println!("adaptation: sent camera RTP {sent:?}");
        let broken = sent.sequence_breaks
            + sent.timestamps_back
            + sent.ssrc_changes
            + sent.payload_type_changes;
        if sent.packets == 0 || broken != 0 {
            return Err(format!("the camera's RTP wasn't one stream: {sent:?}").into());
        }
    }
    receiver.leave().await?;
    publisher.leave().await?;
    println!(
        "adaptation: {seconds} s ({adaptation:?}), longest voice gap {} ms, {freezes} freezes outside suspension (longest {} ms), {suspensions} suspensions ({} s), {out_of_order} frames out of order, offers {offers} → {offers_after}, decoded at the end: {recovered}",
        longest_silence.as_millis(),
        longest_freeze.as_millis(),
        suspended_for.as_secs(),
    );
    // `PAPO_CALL_PROOF_EXPECT_ADAPTATION=unavailable`: a host without the estimator, which must
    // say so and send at the fixed rate.
    let expected = match std::env::var("PAPO_CALL_PROOF_EXPECT_ADAPTATION").as_deref() {
        Ok("unavailable") => SendAdaptation::Unavailable,
        _ => SendAdaptation::Active,
    };
    if adaptation != Some(expected) {
        return Err(format!("adaptation was {adaptation:?}, expected {expected:?}").into());
    }
    if longest_silence > LONGEST_SILENCE {
        return Err(format!(
            "the publisher went unheard for {} ms",
            longest_silence.as_millis()
        )
        .into());
    }
    if offers_after != offers {
        return Err(format!("adapting made offers: {offers} → {offers_after}").into());
    }
    if !recovered {
        return Err("the camera wasn't decoded again by the end".into());
    }
    Ok(())
}

/// This process's resident memory and the GPU memory its DRM clients hold, in MiB; 0 where it
/// can't be read.
fn memory() -> (u64, u64) {
    let kib = |text: &str, key: &str| -> u64 {
        text.lines()
            .find_map(|line| line.strip_prefix(key))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|value| value.parse().ok())
            .unwrap_or(0)
    };
    let rss =
        std::fs::read_to_string("/proc/self/status").map_or(0, |status| kib(&status, "VmRSS:"));
    // One DRM client can have several descriptors (libdrm shares a device): count each once.
    let mut clients = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir("/proc/self/fdinfo")
        .into_iter()
        .flatten()
        .flatten()
    {
        let Ok(info) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        if let Some(client) = info
            .lines()
            .find_map(|line| line.strip_prefix("drm-client-id:"))
        {
            clients.insert(client.trim().to_owned(), kib(&info, "drm-memory-vram:"));
        }
    }
    (rss / 1024, clients.values().sum::<u64>() / 1024)
}

/// One endpoint's last statistics window, compactly: round trip, loss sent and received (‰),
/// jitter, sent rate and estimate; `-` where not measured.
fn metrics_line(metrics: Option<papo_sdk::ConnectionMetrics>) -> String {
    let Some(metrics) = metrics else {
        return "none".to_owned();
    };
    let shown =
        |value: Option<u32>| value.map_or_else(|| "-".to_owned(), |value| value.to_string());
    format!(
        "rtt {} ms, loss sent {}‰ received {}‰, jitter {} ms, sent {} kb/s, estimate {} kb/s",
        shown(metrics.round_trip_ms),
        shown(metrics.sent_loss_permille.map(u32::from)),
        shown(metrics.received_loss_permille.map(u32::from)),
        shown(metrics.received_jitter_ms),
        shown(metrics.sent_bps.map(|bps| bps / 1000)),
        shown(metrics.estimate_bps.map(|bps| bps / 1000)),
    )
}
