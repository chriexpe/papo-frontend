//! The presenter from frames a test hands the destination, as the engine's decoder would.

use std::sync::mpsc;
use std::time::Duration;

use gstreamer as gst;
use papo_sdk::{Uuid, VideoDestinationId, VideoKind, VideoTarget};
use rune::native_surface::Format;

use super::*;

/// How long a test waits for the packer thread before failing.
const PATIENCE: Duration = Duration::from_secs(5);

fn destination() -> Arc<CpuVideoDestination> {
    Arc::new(CpuVideoDestination::new(
        VideoDestinationId::from_raw(1),
        VideoTarget {
            participant: Uuid::nil(),
            kind: VideoKind::Camera,
        },
    ))
}

fn nv12(width: i32, height: i32) -> gst::Sample {
    gst::init().unwrap();
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "NV12")
        .field("width", width)
        .field("height", height)
        .field("colorimetry", "bt709")
        .build();
    let info = gstreamer_video::VideoInfo::from_caps(&caps).unwrap();
    let buffer = gst::Buffer::with_size(info.size()).unwrap();
    gst::Sample::builder().caps(&caps).buffer(&buffer).build()
}

/// Whether `done` holds within [`PATIENCE`], asked every few milliseconds.
fn eventually(mut done: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + PATIENCE;
    while Instant::now() < until {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

/// A presenter whose pushes arrive on the returned channel.
fn presenter(destination: &Arc<CpuVideoDestination>) -> (CallVideo, mpsc::Receiver<PushedFrame>) {
    let video = CallVideo::new(Arc::clone(destination));
    let (pushed, frames) = mpsc::channel();
    let pushed = Mutex::new(pushed);
    video.observe(Arc::new(move |frame| {
        let _ = lock(&pushed).send(frame);
    }));
    (video, frames)
}

/// A channel that hears every time the surface's picture changes.
fn surface_changes(surface: &NativeSurface) -> mpsc::Receiver<()> {
    let (tell, heard) = mpsc::channel();
    let tell = Mutex::new(tell);
    surface.set_waker(Arc::new(move || {
        let _ = lock(&tell).send(());
    }));
    heard
}

#[test]
fn a_frame_reaches_the_surface_when_it_arrives() {
    let destination = destination();
    let (video, pushed) = presenter(&destination);
    let route = destination.start_route();
    assert!(destination.offer(route, &nv12(64, 36)));
    let frame = pushed.recv_timeout(PATIENCE).unwrap();
    let shown = video.surface().latest().unwrap();
    assert_eq!(shown.id, frame.frame_id);
    assert_eq!(shown.size, [64, 36]);
    assert_eq!(shown.format, Format::Nv12Video);
    assert!(frame.arrived_at <= frame.pushed_at);
    assert_eq!(video.last_frame_at(), Some(frame.arrived_at));
}

#[test]
fn frames_already_waiting_are_shown_by_a_new_presenter() {
    let destination = destination();
    let route = destination.start_route();
    assert!(destination.offer(route, &nv12(16, 16)));
    // The presenter takes the waiting frame at once, possibly before an observer could be set:
    // the surface is what shows it.
    let video = CallVideo::new(Arc::clone(&destination));
    assert!(eventually(|| video.surface().latest().is_some()));
}

#[test]
fn an_odd_size_loses_its_last_column_and_row_instead_of_failing() {
    let destination = destination();
    let (video, pushed) = presenter(&destination);
    let route = destination.start_route();
    assert!(destination.offer(route, &nv12(65, 37)));
    pushed.recv_timeout(PATIENCE).unwrap();
    assert_eq!(video.surface().latest().unwrap().size, [64, 36]);
}

#[test]
fn a_new_route_clears_the_previous_routes_picture() {
    let destination = destination();
    let (video, pushed) = presenter(&destination);
    let route = destination.start_route();
    assert!(destination.offer(route, &nv12(16, 16)));
    pushed.recv_timeout(PATIENCE).unwrap();
    let changes = surface_changes(video.surface());
    let next = destination.start_route();
    changes.recv_timeout(PATIENCE).unwrap();
    assert!(video.surface().latest().is_none());
    assert_eq!(video.last_frame_at(), None);
    // The new route's frames show again, with later ids.
    assert!(destination.offer(next, &nv12(16, 16)));
    let frame = pushed.recv_timeout(PATIENCE).unwrap();
    assert_eq!(video.surface().latest().unwrap().id, frame.frame_id);
}

#[test]
fn ids_keep_increasing_across_frames() {
    let destination = destination();
    let (_video, pushed) = presenter(&destination);
    let route = destination.start_route();
    let mut last = 0;
    for _ in 0..5 {
        assert!(destination.offer(route, &nv12(16, 16)));
        let frame = pushed.recv_timeout(PATIENCE).unwrap();
        assert!(frame.frame_id > last);
        last = frame.frame_id;
    }
}

#[test]
fn letting_the_presenter_go_clears_the_picture_and_stops_its_frames() {
    let destination = destination();
    let (video, pushed) = presenter(&destination);
    let route = destination.start_route();
    assert!(destination.offer(route, &nv12(16, 16)));
    pushed.recv_timeout(PATIENCE).unwrap();
    let surface = video.surface().clone();
    drop(video);
    assert!(surface.latest().is_none());
    assert!(destination.offer(route, &nv12(16, 16)));
    // Nobody was woken to take it: it still waits (once the packer let the first frame's lease
    // go, which may come just after the push was observed), and the surface stays empty.
    assert!(eventually(|| destination.take().is_some()));
    assert!(surface.latest().is_none());
    assert!(pushed.try_recv().is_err());
}

#[test]
fn a_revoked_destination_takes_its_picture_down() {
    let destination = destination();
    let (video, pushed) = presenter(&destination);
    let route = destination.start_route();
    assert!(destination.offer(route, &nv12(16, 16)));
    pushed.recv_timeout(PATIENCE).unwrap();
    let changes = surface_changes(video.surface());
    destination.revoke();
    changes.recv_timeout(PATIENCE).unwrap();
    assert!(video.surface().latest().is_none());
}

#[test]
fn a_presenter_let_go_after_its_successor_leaves_the_successor_woken() {
    let destination = destination();
    let (first, _) = presenter(&destination);
    let (second, pushed) = presenter(&destination);
    drop(first);
    let route = destination.start_route();
    assert!(destination.offer(route, &nv12(16, 16)));
    let frame = pushed.recv_timeout(PATIENCE).unwrap();
    assert_eq!(second.surface().latest().unwrap().id, frame.frame_id);
}

#[test]
fn your_camera_is_mirrored_on_the_surface_only() {
    let video = CallVideo::new(destination());
    video.set_mirrored(true);
    assert!(video.surface().is_mirrored());
}

#[test]
fn a_view_draws_the_picture_only_while_it_is_the_current_route_s() {
    let destination = destination();
    let (video, pushed) = presenter(&destination);
    assert!(!video.has_picture(), "nothing came yet");
    let route = destination.start_route();
    assert!(destination.offer(route, &nv12(16, 16)));
    pushed.recv_timeout(PATIENCE).unwrap();
    assert!(video.has_picture());

    // A new route hides the picture at once, before the packer clears the surface.
    let _next = destination.start_route();
    assert!(!video.has_picture());
}

#[test]
fn a_revoked_destination_has_no_picture_at_once() {
    let destination = destination();
    let (video, pushed) = presenter(&destination);
    let route = destination.start_route();
    assert!(destination.offer(route, &nv12(16, 16)));
    pushed.recv_timeout(PATIENCE).unwrap();
    destination.revoke();
    assert!(!video.has_picture());
}

#[test]
fn a_tile_is_shaped_by_the_picture_shown() {
    let destination = destination();
    let (video, pushed) = presenter(&destination);
    assert_eq!(video.picture_aspect(), None);
    let route = destination.start_route();
    assert!(destination.offer(route, &nv12(36, 64)));
    pushed.recv_timeout(PATIENCE).unwrap();
    let aspect = video.picture_aspect().unwrap();
    assert!((aspect - 36.0 / 64.0).abs() < 1e-6, "portrait: {aspect}");
    let _next = destination.start_route();
    assert_eq!(video.picture_aspect(), None, "a new route has no shape yet");
}
