//! The camera through the backend, on papo-call's synthetic camera: another endpoint
//! decodes it in order and close behind the local preview, then through repeated off and on
//! cycles it stops and comes back for the receiver, the capture is released while off, the
//! offers keep the same m-lines, and the publisher's voice never pauses at the receiver.

use super::{
    Result, backend_room,
    camera_proof::{destination, live},
    endpoint::{Endpoint, SYNTHETIC},
    tone,
};
use papo_call::{CpuVideoDestination, synthetic_frame_number};
use papo_sdk::{CaptureState, Uuid, VideoCodec, VideoKind};
use std::time::Duration;
use tokio::time::Instant;

const CYCLES: usize = 4;
const PUBLISHER_TONE_HZ: f64 = 520.0;
/// The longest the publisher's voice may go unheard at the receiver.
const LONGEST_SILENCE: Duration = Duration::from_millis(500);

/// Both endpoints, driven together, keeping track of how long the receiver goes without
/// hearing the publisher.
struct Pair {
    publisher: Endpoint,
    receiver: Endpoint,
    owner: Uuid,
    heard_at: Option<Instant>,
    longest_silence: Duration,
}

impl Pair {
    async fn drive(&mut self) -> Result {
        super::drive(&mut self.publisher, &mut self.receiver).await?;
        while let Ok(samples) = self.receiver.pcm.try_recv() {
            if tone(&samples, PUBLISHER_TONE_HZ) > 100.0 {
                let now = Instant::now();
                if let Some(before) = self.heard_at {
                    self.longest_silence = self.longest_silence.max(now - before);
                }
                self.heard_at = Some(now);
            }
        }
        Ok(())
    }

    /// Keeps both going until `done`, failing with `what` after `within`.
    async fn until(
        &mut self,
        within: Duration,
        what: &str,
        done: impl Fn(&Self) -> bool,
    ) -> Result {
        let limit = Instant::now() + within;
        while !done(self) {
            if Instant::now() > limit {
                return Err(format!(
                    "{what} (server says camera {:?}; publisher {:?}, offers {:?})",
                    self.receiver.cameras_on.get(&self.owner),
                    self.publisher.camera_capture,
                    self.publisher.offer_lines,
                )
                .into());
            }
            self.drive().await?;
        }
        Ok(())
    }

    fn decoded(&self) -> Option<&CpuVideoDestination> {
        self.receiver
            .video
            .get(&(self.owner, VideoKind::Camera))
            .map(AsRef::as_ref)
    }

    /// Once the server says the camera is on, subscribes until the receiver decodes it, then
    /// reads `span` of frames: (frames, median and maximum lag behind `preview` in frames).
    async fn received(
        &mut self,
        span: Duration,
        preview: Option<&CpuVideoDestination>,
        what: &str,
    ) -> Result<(usize, u16, u16)> {
        let owner = self.owner;
        self.until(
            Duration::from_secs(8),
            &format!("{what}: never said on"),
            |pair| pair.receiver.cameras_on.get(&owner) == Some(&true),
        )
        .await?;
        let limit = Instant::now() + Duration::from_secs(8);
        let mut retries = 0u32;
        while self.decoded().and_then(CpuVideoDestination::take).is_none() {
            if Instant::now() > limit {
                return Err(format!("{what}: the receiver never decoded the camera").into());
            }
            if retries.is_multiple_of(50) {
                self.receiver
                    .interest(owner, VideoKind::Camera, true)
                    .await?;
            }
            retries += 1;
            self.drive().await?;
        }
        let (mut numbers, mut lags) = (Vec::new(), Vec::new());
        let mut shown = None;
        let until = Instant::now() + span;
        while Instant::now() < until {
            self.drive().await?;
            if let Some(frame) = preview.and_then(CpuVideoDestination::take) {
                shown = frame.with_planes(synthetic_frame_number)?;
            }
            if let Some(frame) = self.decoded().and_then(CpuVideoDestination::take) {
                let number = frame
                    .with_planes(synthetic_frame_number)?
                    .ok_or("an unstamped decoded frame")?;
                numbers.push(number);
                if let Some(shown) = shown {
                    lags.push(shown.wrapping_sub(number));
                }
            }
        }
        let expected = usize::try_from(span.as_millis() / 50)?;
        live(
            &numbers,
            expected,
            &format!("{what}: decoded by the other endpoint"),
        )?;
        lags.sort_unstable();
        let median = lags.get(lags.len() / 2).copied().unwrap_or(0);
        let max = lags.last().copied().unwrap_or(0);
        if max > 30 {
            return Err(format!("{what}: decoded frames lag the preview by up to {max}").into());
        }
        Ok((numbers.len(), median, max))
    }

    /// Turns the camera off: the server says so, nothing more is decoded, the capture is let go.
    async fn off(&mut self, cycle: usize) -> Result {
        self.publisher.camera(false).await?;
        let owner = self.owner;
        self.until(Duration::from_secs(5), "never said off", |pair| {
            pair.receiver.cameras_on.get(&owner) == Some(&false)
        })
        .await?;
        let settle = Instant::now() + Duration::from_millis(300);
        while Instant::now() < settle {
            self.drive().await?;
        }
        let _ = self.decoded().and_then(CpuVideoDestination::take);
        let quiet = Instant::now() + Duration::from_millis(700);
        let mut stray = 0;
        while Instant::now() < quiet {
            self.drive().await?;
            stray += usize::from(self.decoded().and_then(CpuVideoDestination::take).is_some());
        }
        if stray != 0 || self.publisher.camera_capture != CaptureState::Inactive {
            return Err(format!(
                "cycle {cycle} off: {stray} frames decoded, capture {:?}",
                self.publisher.camera_capture
            )
            .into());
        }
        Ok(())
    }
}

pub(super) async fn run(address: &str, password: &str, codec: VideoCodec) -> Result {
    let (a, b, owner, channel) = backend_room(address, password).await?;
    let publisher = Endpoint::join(&a, &channel, PUBLISHER_TONE_HZ, SYNTHETIC).await?;
    let receiver = Endpoint::join(&b, &channel, 760.0, "green").await?;
    let mut pair = Pair {
        publisher,
        receiver,
        owner,
        heard_at: None,
        longest_silence: Duration::ZERO,
    };
    pair.until(Duration::from_secs(10), "never connected", |pair| {
        pair.publisher.connected && pair.receiver.connected
    })
    .await?;
    if pair.publisher.codec != Some(codec) || pair.receiver.codec != Some(codec) {
        return Err(format!("room codec {:?}, expected {codec:?}", pair.publisher.codec).into());
    }
    pair.publisher.mute(false).await?;

    // First publication, with the local preview on the same capture.
    let preview = destination(100);
    pair.publisher.preview(Some(&preview))?;
    pair.publisher.camera(true).await?;
    let (frames, lag_median, lag_max) = pair
        .received(Duration::from_secs(2), Some(&preview), "first")
        .await?;
    println!(
        "Synthetic camera through the backend ({codec:?}): {frames} frames decoded in order over 2 s, {lag_median} frames behind the preview (max {lag_max})"
    );

    // Off and on again, without a preview: each off lets the camera go.
    pair.publisher.preview(None)?;
    let lines_before = pair.publisher.offer_lines.len();
    for cycle in 1..=CYCLES {
        pair.off(cycle).await?;
        pair.publisher.camera(true).await?;
        pair.received(Duration::from_secs(1), None, &format!("cycle {cycle} on"))
            .await?;
    }
    let lines: Vec<usize> = pair.publisher.offer_lines[lines_before - 1..].to_vec();
    let opened = pair.publisher.cameras_opened();
    let silence = pair.longest_silence;
    pair.receiver.leave().await?;
    pair.publisher.leave().await?;
    if lines.windows(2).any(|pair| pair[0] != pair[1]) {
        return Err(format!("the offers' m-lines changed: {lines:?}").into());
    }
    if opened != 1 + CYCLES {
        return Err(format!("the camera was opened {opened} times").into());
    }
    if silence > LONGEST_SILENCE {
        return Err(format!("the publisher went unheard for {} ms", silence.as_millis()).into());
    }
    println!(
        "{CYCLES} off/on cycles: off said and nothing decoded, the capture released, back on for the receiver each time; {} offers of {} m-lines; longest gap in the publisher's voice {} ms",
        lines.len(),
        lines.first().copied().unwrap_or(0),
        silence.as_millis()
    );
    Ok(())
}
