//! Screen audio received through the pinned backend (D11 B5): a listener on papo-call and two
//! test publishers sharing with sound (`screen_publisher.rs`), each voice and each share's sound
//! a tone of its own, heard in what the listener's call plays.
//!
//! Establishes, on the real SFU: a publisher's microphone and share's sound arrive on distinct
//! routes and play together; a share is heard only once subscribed, and without its picture;
//! each source's gain and mute is its own, and sound off covers both; subscribing and dropping
//! the share's picture never interrupts its sound; a share stopped is released by the server and
//! must be asked for again when it restarts; two shares at once on the two lines; a line given
//! to another publisher never plays the previous one's sound; a publisher leaving takes their
//! sound; subscriptions never renegotiate the call's lines; the call drains on leave.
//!
//! The listener plays whatever the server routes, as papo-call does: what the SDK asks for and
//! filters is proven by its own tests. Run through `scripts/papo-backend-proof.py
//! --media-codec vp8` with `PAPO_CALL_PROOF_SCREEN_AUDIO=1`.

use super::heard_tones::Heard;
use super::{
    Result,
    endpoint::{self, Endpoint},
    login,
    screen_publisher::{self, ScreenPublisher},
};

use papo_api::wire::{CreateChannelRequest, CreateServerRequest};
use papo_sdk::{
    AudioSource, AudioTarget, MediaCommand, PlaybackSettings, Uuid, VideoCodec, VideoKind,
};
use std::time::Duration;

// Multiples of 100 Hz, which a 10 ms buffer tells apart exactly, and far enough apart that
// none leaks into another's measure.
const LISTENER_HZ: f64 = 700.0;
const ANA_VOICE_HZ: f64 = 500.0;
const ANA_SCREEN_HZ: f64 = 1300.0;
const BIA_VOICE_HZ: f64 = 900.0;
const BIA_SCREEN_HZ: f64 = 1700.0;
struct Call {
    listener: Endpoint,
    ana: ScreenPublisher,
    bia: Option<ScreenPublisher>,
}

/// The participant whose input came first.
enum Input {
    Listener(endpoint::Input),
    Ana(screen_publisher::Input),
    Bia(screen_publisher::Input),
    Quiet,
}

impl Call {
    /// Handles whichever participant has something first, or returns after 20 ms of quiet so
    /// the caller can take what the call played. Only the waiting is raced: what one
    /// participant received is always handled whole.
    async fn step(&mut self) -> Result {
        let bia = async {
            match self.bia.as_mut() {
                Some(bia) => bia.input().await,
                None => std::future::pending().await,
            }
        };
        let input = tokio::select! {
            input = self.listener.input() => Input::Listener(input?),
            input = self.ana.input() => Input::Ana(input?),
            input = bia => Input::Bia(input?),
            () = tokio::time::sleep(Duration::from_millis(20)) => Input::Quiet,
        };
        match input {
            Input::Listener(input) => self.listener.handle(input).await,
            Input::Ana(input) => self.ana.handle(input).await,
            Input::Bia(input) => match self.bia.as_mut() {
                Some(bia) => bia.handle(input).await,
                None => Ok(()),
            },
            Input::Quiet => Ok(()),
        }
    }

    async fn until(&mut self, what: &str, done: impl Fn(&Endpoint) -> bool) -> Result {
        let limit = tokio::time::Instant::now() + Duration::from_secs(15);
        while !done(&self.listener) {
            if tokio::time::Instant::now() > limit {
                return Err(format!(
                    "timed out waiting for {what} (sharing {:?}, routes {:?})",
                    self.listener.screen_audio_on, self.listener.audio_routes
                )
                .into());
            }
            self.step().await?;
        }
        Ok(())
    }

    /// The next `count` buffers the call plays, after `settle` more let a change land.
    async fn hear(&mut self, settle: usize, count: usize) -> Result<Heard> {
        while self.listener.pcm.try_recv().is_ok() {}
        let mut buffers = Vec::new();
        let mut skipped = 0;
        while buffers.len() < count {
            self.step().await?;
            while let Ok(samples) = self.listener.pcm.try_recv() {
                if skipped < settle {
                    skipped += 1;
                } else {
                    buffers.push(samples);
                }
            }
        }
        Ok(Heard { buffers })
    }

    fn screen_route(&self, who: Uuid) -> Option<String> {
        route(&self.listener, who, AudioSource::Screen)
    }
}

fn route(listener: &Endpoint, who: Uuid, source: AudioSource) -> Option<String> {
    listener
        .audio_routes
        .iter()
        .find(|route| route.user == who && route.source == source)
        .map(|route| route.track_id.clone())
}

fn sharing(listener: &Endpoint, who: Uuid) -> bool {
    listener.screen_audio_on.get(&who).copied().unwrap_or(false)
}

async fn user(address: &str, name: &str, password: &str) -> Result<(papo_api::RestClient, Uuid)> {
    let rest = login(address, name, password, true).await?;
    let id = super::endpoint::whoami(&rest).await?;
    Ok((rest, id))
}

pub(super) async fn run(address: &str, password: &str) -> Result {
    let (ana_rest, ana) = user(address, "sharer-ana", password).await?;
    ana_rest
        .create_server(&CreateServerRequest {
            name: "Screen audio proof".into(),
            public: Some(true),
            ..Default::default()
        })
        .await?;
    let channel = ana_rest
        .create_channel(&CreateChannelRequest {
            name: "screen-audio".into(),
            r#type: Some("voice".into()),
            ..Default::default()
        })
        .await?
        .id
        .ok_or("channel missing")?;
    let (listener_rest, _) = user(address, "listener", password).await?;
    let (bia_rest, bia) = user(address, "sharer-bia", password).await?;

    let listener = Endpoint::join(&listener_rest, &channel, LISTENER_HZ, "red").await?;
    let ana_publisher =
        ScreenPublisher::join(&ana_rest, &channel, ANA_VOICE_HZ, ANA_SCREEN_HZ).await?;
    let bia_publisher =
        ScreenPublisher::join(&bia_rest, &channel, BIA_VOICE_HZ, BIA_SCREEN_HZ).await?;
    let mut call = Call {
        listener,
        ana: ana_publisher,
        bia: Some(bia_publisher),
    };
    call.until("the listener connected", |listener| listener.connected)
        .await?;
    if call.listener.codec != Some(VideoCodec::Vp8) {
        return Err("the screen-audio proof runs in a VP8 room (--media-codec vp8)".into());
    }
    let first_lines = call.listener.offer_lines.clone();
    call.until("both shares' sound announced", |listener| {
        sharing(listener, ana) && sharing(listener, bia)
    })
    .await?;

    call.until("both voices routed", |listener| {
        route(listener, ana, AudioSource::Microphone).is_some()
            && route(listener, bia, AudioSource::Microphone).is_some()
    })
    .await?;

    // Not asked for: her voice only.
    call.hear(20, 40).await?.expect(
        "before subscribing",
        &[ANA_VOICE_HZ, BIA_VOICE_HZ],
        &[ANA_SCREEN_HZ, BIA_SCREEN_HZ],
    )?;

    // Asked for, without its picture: both, on distinct routes.
    call.listener.screen_audio(ana, true).await?;
    call.until("Ana's share's route", |listener| {
        route(listener, ana, AudioSource::Screen).is_some()
    })
    .await?;
    let ana_line = call.screen_route(ana).ok_or("no share route")?;
    let ana_voice_line = route(&call.listener, ana, AudioSource::Microphone).ok_or("no voice")?;
    assert!(ana_line.starts_with("papo-screen-audio-") && ana_voice_line != ana_line);
    let both = call.hear(20, 40).await?;
    both.expect(
        "voice and share together",
        &[ANA_VOICE_HZ, ANA_SCREEN_HZ],
        &[],
    )?;
    assert!(
        !call
            .listener
            .publisher_tracks
            .contains_key(&(ana, VideoKind::Screen)),
        "the share's picture was never asked for"
    );

    // A second share at once, on the other line. Asked for before Ana's share restarts: a
    // line first received after that stays silent (open in the D11 plan).
    // One voice event per 200 ms is the server's pace for each connection.
    tokio::time::sleep(Duration::from_millis(250)).await;
    call.listener.screen_audio(bia, true).await?;
    call.until("Bia's share's route", |listener| {
        route(listener, bia, AudioSource::Screen).is_some()
    })
    .await?;
    let bia_line = call.screen_route(bia).ok_or("no share route")?;
    assert_ne!(bia_line, ana_line, "two shares, two lines");
    call.hear(20, 40).await?.expect(
        "two shares",
        &[ANA_VOICE_HZ, ANA_SCREEN_HZ, BIA_VOICE_HZ, BIA_SCREEN_HZ],
        &[],
    )?;

    // Each source's own mute and gain.
    let muted = PlaybackSettings::new(100, true);
    let full = PlaybackSettings::default();
    call.listener.playback(AudioTarget::screen(ana), muted)?;
    call.hear(10, 40)
        .await?
        .expect("share muted", &[ANA_VOICE_HZ], &[ANA_SCREEN_HZ])?;
    call.listener.playback(AudioTarget::screen(ana), full)?;
    call.listener
        .playback(AudioTarget::microphone(ana), muted)?;
    call.hear(10, 40)
        .await?
        .expect("voice muted", &[ANA_SCREEN_HZ], &[ANA_VOICE_HZ])?;
    call.listener.playback(AudioTarget::microphone(ana), full)?;
    let before = call.hear(10, 60).await?;
    call.listener.playback(
        AudioTarget::microphone(ana),
        PlaybackSettings::new(200, false),
    )?;
    let louder = call.hear(10, 60).await?;
    let voice_gain = louder.level(ANA_VOICE_HZ) / before.level(ANA_VOICE_HZ);
    let share_gain = louder.level(ANA_SCREEN_HZ) / before.level(ANA_SCREEN_HZ);
    if voice_gain < 1.6 || !(0.75..1.33).contains(&share_gain) {
        return Err(
            format!("voice at 200 %: voice ×{voice_gain:.2}, share ×{share_gain:.2}").into(),
        );
    }
    call.listener.playback(AudioTarget::microphone(ana), full)?;
    call.listener
        .lease
        .send(MediaCommand::SetSoundOff { off: true })?;
    call.hear(10, 40)
        .await?
        .expect("sound off", &[], &[ANA_VOICE_HZ, ANA_SCREEN_HZ])?;
    call.listener
        .lease
        .send(MediaCommand::SetSoundOff { off: false })?;
    call.hear(10, 40)
        .await?
        .expect("sound back", &[ANA_VOICE_HZ, ANA_SCREEN_HZ], &[])?;

    // The share's picture asked for and dropped: its sound goes on throughout.
    call.listener.interest(ana, VideoKind::Screen, true).await?;
    let mut picture = Heard {
        buffers: Vec::new(),
    };
    let limit = tokio::time::Instant::now() + Duration::from_secs(15);
    while !call
        .listener
        .publisher_tracks
        .contains_key(&(ana, VideoKind::Screen))
    {
        if tokio::time::Instant::now() > limit {
            return Err("the share's picture never arrived".into());
        }
        picture.buffers.extend(call.hear(0, 5).await?.buffers);
    }
    call.listener
        .interest(ana, VideoKind::Screen, false)
        .await?;
    picture.buffers.extend(call.hear(0, 60).await?.buffers);
    picture.expect("picture asked for and dropped", &[ANA_SCREEN_HZ], &[])?;
    let picture_share = picture.share(ANA_SCREEN_HZ);

    // Stopped: released by the server, her voice goes on.
    call.ana.stop_sharing().await?;
    call.until("Ana's share stopped", |listener| {
        !sharing(listener, ana) && route(listener, ana, AudioSource::Screen).is_none()
    })
    .await?;
    call.hear(10, 40)
        .await?
        .expect("share stopped", &[ANA_VOICE_HZ], &[ANA_SCREEN_HZ])?;

    // Restarted: silent until asked for again.
    call.ana.share_again().await?;
    call.until("Ana's share again", |listener| sharing(listener, ana))
        .await?;
    call.hear(20, 40).await?.expect(
        "restarted, not asked for",
        &[ANA_VOICE_HZ],
        &[ANA_SCREEN_HZ],
    )?;
    call.listener.screen_audio(ana, true).await?;
    call.until("Ana's share's route again", |listener| {
        route(listener, ana, AudioSource::Screen).is_some()
    })
    .await?;
    call.hear(20, 40).await?.expect(
        "restarted and asked for",
        &[ANA_VOICE_HZ, ANA_SCREEN_HZ],
        &[],
    )?;
    let ana_line = call.screen_route(ana).ok_or("no share route")?;

    // Ana's share muted for you, then her line given to Bia: Ana's sound never plays as Bia's.
    call.listener.playback(AudioTarget::screen(ana), muted)?;
    let mut handover = call.hear(10, 10).await?;
    call.listener.screen_audio(bia, false).await?;
    handover.buffers.extend(call.hear(0, 25).await?.buffers);
    call.listener.screen_audio(ana, false).await?;
    handover.buffers.extend(call.hear(0, 25).await?.buffers);
    call.listener.screen_audio(bia, true).await?;
    let limit = tokio::time::Instant::now() + Duration::from_secs(15);
    while call.screen_route(bia).as_deref() != Some(ana_line.as_str()) {
        if tokio::time::Instant::now() > limit {
            return Err(format!(
                "Bia never took Ana's line: {:?}",
                call.listener.audio_routes
            )
            .into());
        }
        handover.buffers.extend(call.hear(0, 5).await?.buffers);
    }
    let after = call.hear(10, 40).await?;
    after.expect("Bia on Ana's line", &[BIA_SCREEN_HZ], &[ANA_SCREEN_HZ])?;
    handover.expect("handing over a line", &[], &[ANA_SCREEN_HZ])?;

    // Bia leaves: her voice and share go with her.
    if let Some(bia_publisher) = call.bia.take() {
        bia_publisher.leave().await?;
    }
    call.until("Bia gone", |listener| {
        route(listener, bia, AudioSource::Screen).is_none()
            && route(listener, bia, AudioSource::Microphone).is_none()
    })
    .await?;
    call.hear(20, 40)
        .await?
        .expect("Bia left", &[ANA_VOICE_HZ], &[BIA_VOICE_HZ, BIA_SCREEN_HZ])?;

    // No subscription renegotiated the listener's lines.
    if call.listener.offer_lines != first_lines {
        return Err(format!(
            "the listener's offers changed: {first_lines:?} then {:?}",
            call.listener.offer_lines
        )
        .into());
    }
    let Call { listener, ana, .. } = call;
    ana.leave().await?;
    listener.leave().await?;
    println!(
        "Screen audio on the pinned backend: voice {:.0} and share {:.0} together on {ana_voice_line} \
         and {ana_line}; share heard without its picture; own mute and gain (voice ×{voice_gain:.2}, \
         share ×{share_gain:.2}); sound off; picture asked for and dropped (share in {picture_share:.2} \
         of buffers); stop releases, restart asks again; two shares on {ana_line} and {bia_line}; \
         Bia on Ana's line without her sound; departure; offers {first_lines:?}; drained",
        both.level(ANA_VOICE_HZ),
        both.level(ANA_SCREEN_HZ),
    );
    Ok(())
}
