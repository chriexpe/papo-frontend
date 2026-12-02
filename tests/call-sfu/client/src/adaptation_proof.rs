//! Bandwidth adaptation through the real backend, run inside `tests/call-sfu/impaired-backend.sh`
//! with a shaping schedule. The publisher sends papo-call's busy 720p synthetic camera to a
//! receiver for `seconds`, and with `PAPO_CALL_PROOF_ADAPT_SCREEN` a 720p synthetic shared screen
//! beside it (`still`, as most shared screens are, or `bars`, the camera's scrolling bars whose
//! noise patch doesn't compress: the hardest content); every second the proof prints what the receiver decoded of each (frames, size,
//! freezes) and how long the publisher's voice went unheard, while papo-call logs each estimate
//! and each target on the same clock. It fails if the publisher's voice goes unheard for longer
//! than [`LONGEST_SILENCE`], if the publisher makes an offer after its first publications
//! (adaptation never renegotiates), if a shared screen is ever decoded at another size than its
//! own (it gives up frames, never legibility), or if the receiver decodes a picture nothing over
//! the last seconds (it came back once the link did).

use super::{Result, backend_room, drive, endpoint::Endpoint, endpoint::SYNTHETIC_HD, tone};
use papo_call::{
    CpuVideoDestination, HostScreen, SyntheticCamera, SyntheticDetail, synthetic_frame_number,
};
use papo_sdk::{CameraTransmission, ScreenTransmission, SendAdaptation, Uuid, VideoKind};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;

const PUBLISHER_TONE_HZ: f64 = 520.0;
/// The longest the publisher's voice may go unheard at the receiver.
const LONGEST_SILENCE: Duration = Duration::from_millis(500);
/// A gap between decoded frames longer than this is a freeze.
const FREEZE: Duration = Duration::from_millis(500);
/// The receiver must decode each picture again within the run's last seconds.
const RECOVERED_WITHIN: Duration = Duration::from_secs(10);
/// The shared screen's size, which the receiver must always decode it at.
const SCREEN_PX: [u32; 2] = [1280, 720];

/// What the receiver decoded of one picture, and how often the publisher suspended it.
struct Decoded {
    kind: VideoKind,
    /// Frames this second, and the size of the last.
    frames: u32,
    size_px: [u32; 2],
    freezes: u32,
    longest_freeze: Duration,
    last_frame_at: Option<Instant>,
    last_decoded: Option<Instant>,
    last_number: Option<u16>,
    out_of_order: u32,
    /// Frames decoded at another size than the source's own (a screen's only).
    resized: u32,
    suspensions: u32,
    suspended_since: Option<Instant>,
    suspended_for: Duration,
}

impl Decoded {
    fn new(kind: VideoKind) -> Self {
        Self {
            kind,
            frames: 0,
            size_px: [0, 0],
            freezes: 0,
            longest_freeze: Duration::ZERO,
            last_frame_at: None,
            last_decoded: None,
            last_number: None,
            out_of_order: 0,
            resized: 0,
            suspensions: 0,
            suspended_since: None,
            suspended_for: Duration::ZERO,
        }
    }

    /// Takes what the receiver decoded of this picture by `now`, the publisher having it
    /// `suspended` or not.
    fn observe(
        &mut self,
        receiver: &Endpoint,
        owner: Uuid,
        suspended: bool,
        now: Instant,
    ) -> Result {
        match (suspended, self.suspended_since) {
            (true, None) => {
                self.suspensions += 1;
                self.suspended_since = Some(now);
            }
            (false, Some(since)) => {
                self.suspended_for += now - since;
                self.suspended_since = None;
                // The gap that ends here was the suspension, not a freeze.
                self.last_frame_at = None;
            }
            _ => {}
        }
        let Some(frame) = receiver
            .video
            .get(&(owner, self.kind))
            .and_then(|destination| CpuVideoDestination::take(destination))
        else {
            return Ok(());
        };
        self.frames += 1;
        self.size_px = frame.size_px();
        if self.kind == VideoKind::Screen && self.size_px != SCREEN_PX {
            self.resized += 1;
        }
        if let (Some(before), None) = (self.last_frame_at, self.suspended_since) {
            let gap = now - before;
            if gap > FREEZE {
                self.freezes += 1;
                self.longest_freeze = self.longest_freeze.max(gap);
            }
        }
        self.last_frame_at = Some(now);
        self.last_decoded = Some(now);
        let number = frame.with_planes(synthetic_frame_number)?;
        if let (Some(number), Some(last)) = (number, self.last_number)
            && number.wrapping_sub(last) >= 1000
        {
            self.out_of_order += 1;
        }
        self.last_number = number.or(self.last_number);
        Ok(())
    }

    /// This second's line, starting the next second's count.
    fn second(&mut self) -> String {
        let line = format!(
            "{:?} {:2} fps at {}x{}{}",
            self.kind,
            self.frames,
            self.size_px[0],
            self.size_px[1],
            if self.suspended_since.is_some() {
                " (suspended)"
            } else {
                ""
            },
        );
        self.frames = 0;
        line
    }

    /// The run ended at `end`: the summary, and whether the picture was decoded near the end.
    fn finish(&mut self, end: Instant) -> (String, bool) {
        if let Some(since) = self.suspended_since.take() {
            self.suspended_for += end - since;
        }
        let recovered = self
            .last_decoded
            .is_some_and(|at| end - at < RECOVERED_WITHIN);
        let summary = format!(
            "{:?}: {} freezes outside suspension (longest {} ms), {} suspensions ({} s), {} frames out of order, {} resized, decoded at the end: {recovered}",
            self.kind,
            self.freezes,
            self.longest_freeze.as_millis(),
            self.suspensions,
            self.suspended_for.as_secs(),
            self.out_of_order,
            self.resized,
        );
        (summary, recovered)
    }
}

/// Waits until the receiver hears that the publisher's `kind` is on, then subscribes to it.
async fn subscribed(
    publisher: &mut Endpoint,
    receiver: &mut Endpoint,
    owner: Uuid,
    kind: VideoKind,
) -> Result {
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        let said = match kind {
            VideoKind::Screen => &receiver.screens_on,
            _ => &receiver.cameras_on,
        };
        if said.get(&owner) == Some(&true) {
            break;
        }
        if Instant::now() > limit {
            return Err(format!("the {kind:?} was never announced").into());
        }
        drive(publisher, receiver).await?;
    }
    receiver.interest(owner, kind, true).await
}

pub(super) async fn run(address: &str, password: &str, seconds: u64) -> Result {
    let screen = std::env::var("PAPO_CALL_PROOF_ADAPT_SCREEN").ok();
    let sharing = screen.is_some();
    let (a, b, owner, channel) = backend_room(address, password).await?;
    let mut publisher = Endpoint::join(&a, &channel, PUBLISHER_TONE_HZ, SYNTHETIC_HD).await?;
    let mut receiver = Endpoint::join(&b, &channel, 760.0, "green").await?;
    while !publisher.connected || !receiver.connected {
        drive(&mut publisher, &mut receiver).await?;
    }
    publisher.mute(false).await?;
    publisher.camera(true).await?;
    subscribed(&mut publisher, &mut receiver, owner, VideoKind::Camera).await?;
    let mut pictures = vec![Decoded::new(VideoKind::Camera)];
    if sharing {
        let look = SyntheticCamera {
            width_px: SCREEN_PX[0],
            height_px: SCREEN_PX[1],
            detail: if screen.as_deref() == Some("bars") {
                SyntheticDetail::Bars
            } else {
                SyntheticDetail::Still
            },
        };
        publisher.screen(Some(Arc::new(HostScreen::synthetic(look, || {}))))?;
        subscribed(&mut publisher, &mut receiver, owner, VideoKind::Screen).await?;
        pictures.push(Decoded::new(VideoKind::Screen));
    }
    let offers = publisher.offers;
    eprintln!("adaptation: published (screen: {sharing}), {offers} offers; running {seconds} s");

    let started = Instant::now();
    let end = started + Duration::from_secs(seconds);
    let mut second = started + Duration::from_secs(1);
    let (mut heard_at, mut longest_silence) = (None::<Instant>, Duration::ZERO);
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
        for picture in &mut pictures {
            let suspended = match picture.kind {
                VideoKind::Screen => {
                    publisher.screen_transmission == Some(ScreenTransmission::SuspendedForBandwidth)
                }
                _ => {
                    publisher.camera_transmission == Some(CameraTransmission::SuspendedForBandwidth)
                }
            };
            picture.observe(&receiver, owner, suspended, now)?;
        }
        if now >= second {
            let (rss, vram) = memory();
            peak_memory = (peak_memory.0.max(rss), peak_memory.1.max(vram));
            let at = (now - started).as_secs_f64();
            eprintln!(
                "adaptation: t={at:5.1}s window: publisher {}, receiver {}",
                metrics_line(publisher.connection_metrics),
                metrics_line(receiver.connection_metrics),
            );
            let decoded: Vec<String> = pictures.iter_mut().map(Decoded::second).collect();
            eprintln!(
                "adaptation: t={at:5.1}s decoded {}, voice gap {} ms, offers {}, RSS {rss} MiB, VRAM {vram} MiB",
                decoded.join("; "),
                heard_at.map_or(0, |at| (now - at).as_millis()),
                publisher.offers,
            );
            second += Duration::from_secs(1);
        }
    }
    let finished = Instant::now();
    let adaptation = publisher.send_adaptation;
    let offers_after = publisher.offers;
    let last_memory = memory();
    println!(
        "adaptation: memory (RSS, VRAM) MiB: start {first_memory:?}, peak {peak_memory:?}, end {last_memory:?}"
    );
    #[cfg(feature = "telemetry")]
    {
        let sent = papo_call::telemetry::sent_rtp();
        println!("adaptation: sent video RTP {sent:?}");
        let broken = sent.sequence_breaks
            + sent.timestamps_back
            + sent.ssrc_changes
            + sent.payload_type_changes;
        if sent.packets == 0 || broken != 0 {
            return Err(format!("a line's RTP wasn't one stream: {sent:?}").into());
        }
    }
    receiver.leave().await?;
    publisher.leave().await?;
    println!(
        "adaptation: {seconds} s ({adaptation:?}), longest voice gap {} ms, offers {offers} → {offers_after}",
        longest_silence.as_millis(),
    );
    let mut unrecovered = Vec::new();
    let mut resized = 0;
    for picture in &mut pictures {
        let (summary, recovered) = picture.finish(finished);
        println!("adaptation: {summary}");
        if !recovered {
            unrecovered.push(picture.kind);
        }
        resized += picture.resized;
    }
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
    if resized != 0 {
        return Err(format!("the screen was decoded resized {resized} times").into());
    }
    if !unrecovered.is_empty() {
        return Err(format!("not decoded again by the end: {unrecovered:?}").into());
    }
    Ok(())
}

/// This process's resident memory and the GPU memory its DRM clients hold, in MiB.
fn memory() -> (u64, u64) {
    let usage = super::process_usage::sample();
    (usage.rss_mib, usage.vram_mib)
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
