//! A shared screen through the backend, on papo-call's synthetic pictures: a still 1280×720
//! screen beside the 640×360 camera. Asked for together in a new call, the server tells them
//! apart (the screen decoded at its own size by another endpoint, the camera within its own);
//! another screen replaces the first without an offer; stop and share again cycles stop it and
//! bring it back for the receiver while the camera goes on, with the same m-lines throughout;
//! each source is released when its share ends, the last with the call; and the publisher's
//! voice never pauses at the receiver.

use super::{
    Result, backend_room,
    camera_proof::live,
    endpoint::{Endpoint, SYNTHETIC},
    tone,
};
use papo_call::{
    CpuVideoDestination, HostScreen, SyntheticCamera, SyntheticDetail, synthetic_frame_number,
};
use papo_sdk::{CameraTransmission, ScreenSource, ScreenTransmission, Uuid, VideoCodec, VideoKind};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::time::Instant;

const CYCLES: usize = 3;
const PUBLISHER_TONE_HZ: f64 = 520.0;
/// The longest the publisher's voice may go unheard at the receiver.
const LONGEST_SILENCE: Duration = Duration::from_millis(500);
const SCREEN_PX: [u32; 2] = [1280, 720];
const CAMERA_PX: [u32; 2] = [640, 360];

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
                    "{what} (server says screen {:?}, camera {:?}; publisher {:?}, ends {:?}, offers {:?})",
                    self.receiver.screens_on.get(&self.owner),
                    self.receiver.cameras_on.get(&self.owner),
                    self.publisher.screen_transmission,
                    self.publisher.screen_ends,
                    self.publisher.offer_lines,
                )
                .into());
            }
            self.drive().await?;
        }
        Ok(())
    }

    fn announced(&self, kind: VideoKind) -> Option<bool> {
        let said = match kind {
            VideoKind::Screen => &self.receiver.screens_on,
            _ => &self.receiver.cameras_on,
        };
        said.get(&self.owner).copied()
    }

    /// The publisher sends `kind` now: received by the server and not suspended for bandwidth.
    fn sent(&self, kind: VideoKind) -> bool {
        match kind {
            VideoKind::Screen => {
                self.publisher.screen_transmission == Some(ScreenTransmission::Sending)
            }
            _ => self.publisher.camera_transmission == Some(CameraTransmission::Sending),
        }
    }

    fn decoded(&self, kind: VideoKind) -> Option<&CpuVideoDestination> {
        self.receiver
            .video
            .get(&(self.owner, kind))
            .map(AsRef::as_ref)
    }

    /// Once the server says `kind` is on and the publisher sends it (the budget may hold it back
    /// for a while), subscribes until the receiver decodes it, then reads `span` of its frames,
    /// in order: a screen's each at [`SCREEN_PX`], never scaled; a camera's
    /// within [`CAMERA_PX`], the size its send-rate owner chose. Returns how many.
    async fn received(&mut self, kind: VideoKind, span: Duration, what: &str) -> Result<usize> {
        self.until(
            Duration::from_secs(10),
            &format!("{what}: {kind:?} never said on"),
            |pair| pair.announced(kind) == Some(true),
        )
        .await?;
        self.until(
            Duration::from_secs(20),
            &format!("{what}: {kind:?} never sent"),
            |pair| pair.sent(kind),
        )
        .await?;
        // A frame decoded before a suspension isn't this one's.
        let _ = self.decoded(kind).and_then(CpuVideoDestination::take);
        let owner = self.owner;
        let limit = Instant::now() + Duration::from_secs(8);
        let mut retries = 0u32;
        while self
            .decoded(kind)
            .and_then(CpuVideoDestination::take)
            .is_none()
        {
            if Instant::now() > limit {
                return Err(format!("{what}: the receiver never decoded the {kind:?}").into());
            }
            if retries.is_multiple_of(50) {
                self.receiver.interest(owner, kind, true).await?;
            }
            retries += 1;
            self.drive().await?;
        }
        let mut numbers = Vec::new();
        let until = Instant::now() + span;
        while Instant::now() < until {
            self.drive().await?;
            if let Some(frame) = self.decoded(kind).and_then(CpuVideoDestination::take) {
                let [width, height] = frame.size_px();
                let fits = match kind {
                    VideoKind::Screen => [width, height] == SCREEN_PX,
                    _ => width <= CAMERA_PX[0] && height <= CAMERA_PX[1],
                };
                if !fits {
                    return Err(format!("{what}: the {kind:?} decoded at {width}x{height}").into());
                }
                numbers.push(
                    frame
                        .with_planes(synthetic_frame_number)?
                        .ok_or("an unstamped decoded frame")?,
                );
            }
        }
        // The synthetic pictures run at 30 frames a second. A camera keeps its frame rate: at
        // least 20 of them arrive. A screen gives up motion to keep its picture (its encoder may
        // skip frames, its floor is 5 a second): at least 5.
        let frame_ms = match kind {
            VideoKind::Screen => 200,
            _ => 50,
        };
        let expected = usize::try_from(span.as_millis() / frame_ms)?;
        live(&numbers, expected, &format!("{what}: {kind:?} decoded"))?;
        Ok(numbers.len())
    }

    /// Stops sharing: the server says so and nothing more of the screen is decoded.
    async fn stop(&mut self, cycle: usize) -> Result {
        self.publisher.screen(None)?;
        self.until(Duration::from_secs(5), "screen never said off", |pair| {
            pair.announced(VideoKind::Screen) == Some(false)
        })
        .await?;
        let settle = Instant::now() + Duration::from_millis(300);
        while Instant::now() < settle {
            self.drive().await?;
        }
        let _ = self
            .decoded(VideoKind::Screen)
            .and_then(CpuVideoDestination::take);
        let quiet = Instant::now() + Duration::from_millis(700);
        let mut stray = 0;
        while Instant::now() < quiet {
            self.drive().await?;
            stray += usize::from(
                self.decoded(VideoKind::Screen)
                    .and_then(CpuVideoDestination::take)
                    .is_some(),
            );
        }
        if stray != 0 {
            return Err(format!("cycle {cycle} stopped: {stray} screen frames decoded").into());
        }
        Ok(())
    }
}

/// Synthetic screens counting their releases in `released`.
pub(super) fn screen(released: &Arc<AtomicUsize>) -> Arc<dyn ScreenSource> {
    let released = Arc::clone(released);
    let look = SyntheticCamera {
        width_px: SCREEN_PX[0],
        height_px: SCREEN_PX[1],
        detail: SyntheticDetail::Still,
    };
    Arc::new(HostScreen::synthetic(look, move || {
        released.fetch_add(1, Ordering::AcqRel);
    }))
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
    let released = Arc::new(AtomicUsize::new(0));

    // The camera and a screen asked for together: two new lines, both intents on. Each offer
    // introduces one, so the server classes each by the intents it holds then.
    pair.publisher.camera(true).await?;
    pair.publisher.screen(Some(screen(&released)))?;
    let span = Duration::from_secs(2);
    let screen_frames = pair.received(VideoKind::Screen, span, "together").await?;
    let camera_frames = pair.received(VideoKind::Camera, span, "together").await?;
    pair.until(Duration::from_secs(5), "screen never said sent", |pair| {
        pair.publisher.screen_transmission == Some(ScreenTransmission::Sending)
    })
    .await?;
    println!(
        "Camera and screen asked for together ({codec:?}): {screen_frames} screen frames at {SCREEN_PX:?} and {camera_frames} camera frames within {CAMERA_PX:?} decoded in order over 2 s each"
    );

    // Another screen replaces it on the same line: no offer, the first released.
    let offers = pair.publisher.offers;
    pair.publisher.screen(Some(screen(&released)))?;
    // The new picture numbers its frames from 0: what the receiver decodes is read once it shows.
    let settle = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < settle {
        pair.drive().await?;
        let _ = pair
            .decoded(VideoKind::Screen)
            .and_then(CpuVideoDestination::take);
    }
    pair.received(VideoKind::Screen, Duration::from_secs(1), "replaced")
        .await?;
    if pair.publisher.offers != offers {
        return Err("replacing the screen made an offer".into());
    }
    if released.load(Ordering::Acquire) != 1 {
        return Err("the replaced screen was not released".into());
    }
    pair.until(
        Duration::from_secs(5),
        "replaced: never said sent",
        |pair| pair.publisher.screen_transmission == Some(ScreenTransmission::Sending),
    )
    .await?;

    // Stopped and shared again while the camera goes on.
    let lines_before = pair.publisher.offer_lines.len();
    for cycle in 1..=CYCLES {
        pair.stop(cycle).await?;
        if released.load(Ordering::Acquire) != 1 + cycle {
            return Err(format!("cycle {cycle}: the stopped screen was not released").into());
        }
        pair.received(VideoKind::Camera, Duration::from_secs(1), "camera on")
            .await?;
        pair.publisher.screen(Some(screen(&released)))?;
        pair.received(
            VideoKind::Screen,
            Duration::from_secs(1),
            &format!("cycle {cycle} shared again"),
        )
        .await?;
    }
    let lines: Vec<usize> = pair.publisher.offer_lines[lines_before - 1..].to_vec();
    let silence = pair.longest_silence;
    let ends = pair.publisher.screen_ends.clone();
    pair.receiver.leave().await?;
    pair.publisher.leave().await?;
    if lines.windows(2).any(|pair| pair[0] != pair[1]) {
        return Err(format!("the offers' m-lines changed: {lines:?}").into());
    }
    if !ends.is_empty() {
        return Err(format!("the engine ended shares itself: {ends:?}").into());
    }
    // The call's end releases the last share's screen.
    let limit = Instant::now() + Duration::from_secs(5);
    while released.load(Ordering::Acquire) != 2 + CYCLES {
        if Instant::now() > limit {
            return Err("the call's end didn't release its screen".into());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    if silence > LONGEST_SILENCE {
        return Err(format!("the publisher went unheard for {} ms", silence.as_millis()).into());
    }
    println!(
        "Replaced without an offer; {CYCLES} stop/share cycles with the camera on: off said and nothing decoded, each screen released, back for the receiver; {} offers of {} m-lines; every screen released by the call's end; longest gap in the publisher's voice {} ms",
        lines.len(),
        lines.first().copied().unwrap_or(0),
        silence.as_millis()
    );
    Ok(())
}
