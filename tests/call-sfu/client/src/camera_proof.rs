//! The camera on papo-call's synthetic camera, through the real engine and the Go fixture
//! (VP8): the local preview with nobody receiving, publication and its toggles read from the
//! fixture's upstream packet counts, previews attached and removed during publication without
//! an offer or a reopened camera, the camera kept open by a preview alone, and a camera taken
//! away mid-call. Audio keeps flowing throughout. Frame numbers are the synthetic camera's own
//! stamp, read after decoding. Through the backend, `camera_backend_proof.rs`.

use super::{
    FIXTURE_CHANNEL, Result,
    endpoint::{Endpoint, SYNTHETIC},
    login,
};
use gst::prelude::*;
use gstreamer as gst;
use papo_call::{CpuVideoDestination, synthetic_frame_number};
use papo_sdk::{CameraFailure, CaptureState, Uuid, VideoDestinationId, VideoKind, VideoTarget};
use std::{
    io::{Read, Write},
    sync::{Arc, PoisonError},
    time::Duration,
};

/// Upstream packets the fixture has received so far: (audio, video).
fn upstream(address: &str) -> Result<(u64, u64)> {
    let host = address
        .strip_prefix("http://")
        .ok_or("the fixture's address is plain HTTP")?;
    let mut stream = std::net::TcpStream::connect(host)?;
    write!(
        stream,
        "GET /stats HTTP/1.0\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply)?;
    let count = |key: &str| -> Result<u64> {
        let after = reply
            .split_once(&format!("\"{key}\":"))
            .ok_or("stats without the count")?
            .1;
        let digits: String = after
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        Ok(digits.parse()?)
    };
    Ok((count("audio")?, count("video")?))
}

/// A destination for the local preview.
pub(super) fn preview_destination() -> Arc<CpuVideoDestination> {
    destination(100)
}

pub(super) fn destination(raw: u64) -> Arc<CpuVideoDestination> {
    Arc::new(CpuVideoDestination::new(
        VideoDestinationId::from_raw(raw),
        VideoTarget {
            participant: Uuid::nil(),
            kind: VideoKind::Camera,
        },
    ))
}

/// Keeps the call going for `span`.
async fn pump(client: &mut Endpoint, span: Duration) -> Result {
    let until = tokio::time::Instant::now() + span;
    while tokio::time::Instant::now() < until {
        tokio::select! {
            result = client.step() => result?,
            () = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
    }
    Ok(())
}

/// The frame numbers `destination` shows over `span`, keeping the call going.
async fn numbers_over(
    client: &mut Endpoint,
    destination: &CpuVideoDestination,
    span: Duration,
) -> Result<Vec<u16>> {
    let mut numbers = Vec::new();
    let until = tokio::time::Instant::now() + span;
    while tokio::time::Instant::now() < until {
        pump(client, Duration::from_millis(10)).await?;
        if let Some(frame) = destination.take() {
            numbers.push(
                frame
                    .with_planes(synthetic_frame_number)?
                    .ok_or("an unstamped frame")?,
            );
        }
    }
    Ok(numbers)
}

/// Fresh frames at the camera's rate: at least `minimum`, each newer than the last.
pub(super) fn live(numbers: &[u16], minimum: usize, what: &str) -> Result {
    let ordered = numbers
        .windows(2)
        .all(|pair| pair[1].wrapping_sub(pair[0]) < 1000 && pair[0] != pair[1]);
    if numbers.len() < minimum || !ordered {
        return Err(format!("{what}: {} frames, {numbers:?}", numbers.len()).into());
    }
    Ok(())
}

/// Upstream packets over `span`, after letting a change settle for 300 ms: (audio, video).
async fn upstream_over(client: &mut Endpoint, address: &str, span: Duration) -> Result<(u64, u64)> {
    pump(client, Duration::from_millis(300)).await?;
    let before = upstream(address)?;
    pump(client, span).await?;
    let after = upstream(address)?;
    Ok((after.0 - before.0, after.1 - before.1))
}

/// Waits for the answer to the offer a change of the camera's line makes.
async fn answered(client: &mut Endpoint, answers: u32) -> Result {
    let waiting = async {
        while client.answer_count <= answers {
            client.step().await?;
        }
        Result::Ok(())
    };
    tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .map_err(|_| "no answer to the camera's offer")?
}

/// Makes the open camera fail as another application taking it would.
fn take_camera_away(client: &Endpoint) -> Result {
    let camera = client.camera.lock().unwrap_or_else(PoisonError::into_inner);
    let camera = camera.as_ref().ok_or("no camera was opened")?;
    let error = gst::message::Error::builder(gst::ResourceError::Busy, "taken")
        .src(camera)
        .build();
    camera
        .post_message(error)
        .map_err(|_| "the camera could not post its error")?;
    Ok(())
}

const WINDOW: Duration = Duration::from_millis(600);
/// At 20 ms packets, 600 ms of audio is 30; a little room for scheduling.
const AUDIO_IN_WINDOW: u64 = 20;

pub(super) async fn fixture(address: &str) -> Result {
    let rest = login(address, "fixture", "", false).await?;
    let mut client = Endpoint::join(&rest, FIXTURE_CHANNEL, 660.0, SYNTHETIC).await?;
    while !client.connected {
        client.step().await?;
    }
    client.mute(false).await?;
    let first = destination(100);

    // The preview alone: live frames, nothing sent, no offer.
    client.preview(Some(&first))?;
    let alone = numbers_over(&mut client, &first, Duration::from_secs(1)).await?;
    live(&alone, 20, "preview alone")?;
    let (audio, video) = upstream_over(&mut client, address, WINDOW).await?;
    if video != 0 || audio < AUDIO_IN_WINDOW || client.offers != 1 {
        return Err(format!(
            "preview alone: audio {audio}, video {video}, {} offers",
            client.offers
        )
        .into());
    }

    // Publication on the same capture.
    let answers = client.answer_count;
    client.camera(true).await?;
    answered(&mut client, answers).await?;
    let (audio, video) = upstream_over(&mut client, address, WINDOW).await?;
    if video < 10 || audio < AUDIO_IN_WINDOW {
        return Err(format!("publishing: audio {audio}, video {video}").into());
    }

    // Previews come and go while publishing: no offer, no new capture, sending goes on.
    let offers = client.offers;
    client.preview(None)?;
    let (_, without) = upstream_over(&mut client, address, WINDOW).await?;
    let second = destination(101);
    client.preview(Some(&second))?;
    live(
        &numbers_over(&mut client, &second, Duration::from_secs(1)).await?,
        20,
        "second preview",
    )?;
    let (_, with) = upstream_over(&mut client, address, WINDOW).await?;
    if client.offers != offers || client.cameras_opened() != 1 || without < 10 || with < 10 {
        return Err(format!(
            "preview swap: {} offers (was {offers}), camera opened {} times, video {without} then {with}",
            client.offers,
            client.cameras_opened()
        )
        .into());
    }

    // Off with a preview still bound: nothing sent, the capture stays for the preview.
    let answers = client.answer_count;
    client.camera(false).await?;
    answered(&mut client, answers).await?;
    let (audio, video) = upstream_over(&mut client, address, WINDOW).await?;
    let kept = numbers_over(&mut client, &second, Duration::from_millis(500)).await?;
    if video != 0 || audio < AUDIO_IN_WINDOW || client.camera_capture != CaptureState::Active {
        return Err(format!(
            "off, previewed: audio {audio}, video {video}, {:?}",
            client.camera_capture
        )
        .into());
    }
    live(&kept, 10, "preview after turning off")?;

    // On again over the capture the preview kept: the same line sends again.
    let answers = client.answer_count;
    client.camera(true).await?;
    answered(&mut client, answers).await?;
    let (audio, video) = upstream_over(&mut client, address, WINDOW).await?;
    if video < 10 || audio < AUDIO_IN_WINDOW || client.cameras_opened() != 1 {
        return Err(format!(
            "on, previewed: audio {audio}, video {video}, opened {}",
            client.cameras_opened()
        )
        .into());
    }
    let answers = client.answer_count;
    client.camera(false).await?;
    answered(&mut client, answers).await?;

    // Without the preview the camera closes; on again opens it anew.
    client.preview(None)?;
    pump(&mut client, Duration::from_millis(300)).await?;
    if client.camera_capture != CaptureState::Inactive {
        return Err(format!("closed: {:?}", client.camera_capture).into());
    }
    let answers = client.answer_count;
    client.camera(true).await?;
    answered(&mut client, answers).await?;
    let (audio, video) = upstream_over(&mut client, address, WINDOW).await?;
    if video < 10 || audio < AUDIO_IN_WINDOW || client.cameras_opened() != 2 {
        return Err(format!(
            "on again: audio {audio}, video {video}, opened {}",
            client.cameras_opened()
        )
        .into());
    }

    // Taken away mid-call: the camera stops and says why, and the call's sound goes on. With
    // nothing else wanting it, it ends closed rather than unavailable.
    take_camera_away(&client)?;
    pump(&mut client, Duration::from_millis(500)).await?;
    let (audio, video) = upstream_over(&mut client, address, WINDOW).await?;
    if client.camera_failures != [CameraFailure::Busy]
        || client.camera_capture != CaptureState::Inactive
        || video != 0
        || audio < AUDIO_IN_WINDOW
    {
        return Err(format!(
            "taken away: {:?}, {:?}, audio {audio}, video {video}",
            client.camera_failures, client.camera_capture
        )
        .into());
    }
    client.leave().await?;
    println!(
        "Synthetic camera on the fixture: preview alone {} frames/s with nothing sent; publication, preview swaps (no offer, one capture), off with the preview kept, close and reopen, busy mid-call; audio throughout",
        alone.len()
    );
    Ok(())
}
