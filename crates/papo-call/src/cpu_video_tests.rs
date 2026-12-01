use super::*;
use papo_sdk::{Uuid, VideoKind};

fn destination() -> CpuVideoDestination {
    CpuVideoDestination::new(
        VideoDestinationId::from_raw(1),
        VideoTarget {
            participant: Uuid::nil(),
            kind: VideoKind::Camera,
        },
    )
}

fn first_byte(lease: &CpuVideoFrameLease) -> u8 {
    lease.to_frame().unwrap().bytes[0]
}

fn sample(width: i32, value: u8) -> gst::Sample {
    sample_at_offset(width, value, 0)
}

fn sample_at_offset(width: i32, value: u8, prefix: usize) -> gst::Sample {
    gst::init().unwrap();
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "NV12")
        .field("width", width)
        .field("height", 4_i32)
        .field("framerate", gst::Fraction::new(30, 1))
        .build();
    let info = video::VideoInfo::from_caps(&caps).unwrap();
    let mut buffer = gst::Buffer::with_size(info.size() + prefix).unwrap();
    if prefix != 0 {
        let offsets = [info.offset()[0] + prefix, info.offset()[1] + prefix];
        video::VideoMeta::add_full(
            buffer.get_mut().unwrap(),
            video::VideoFrameFlags::empty(),
            video::VideoFormat::Nv12,
            info.width(),
            info.height(),
            &offsets,
            &info.stride()[..2],
        )
        .unwrap();
    }
    buffer
        .get_mut()
        .unwrap()
        .map_writable()
        .unwrap()
        .as_mut_slice()
        .fill(value);
    gst::Sample::builder().caps(&caps).buffer(&buffer).build()
}

#[test]
fn slow_consumer_gets_latest_after_dropping_checkout() {
    let dest = destination();
    let generation = dest.reset();
    dest.put(generation, &sample(4, 1));
    let first = dest.take().unwrap();
    dest.put(generation, &sample(4, 2));
    dest.put(generation, &sample(4, 3));
    assert!(dest.take().is_none());
    assert_eq!(first_byte(&first), 1);
    drop(first);
    assert_eq!(first_byte(&dest.take().unwrap()), 3);
}

#[test]
fn detach_and_reattach_invalidate_old_frames_and_keep_checkout_bounded() {
    let dest = destination();
    let generation = dest.reset();
    dest.put(generation, &sample(4, 1));
    let old = dest.take().unwrap();
    let next = dest.reset();
    assert!(!old.is_current());
    dest.put(generation, &sample(4, 2));
    dest.put(next, &sample(4, 3));
    assert!(dest.take().is_none());
    drop(old);
    let current = dest.take().unwrap();
    assert!(current.is_current());
    assert_eq!(first_byte(&current), 3);
}

#[test]
fn format_change_invalidates_lease_and_advances_epoch() {
    let dest = destination();
    let generation = dest.reset();
    dest.put(generation, &sample(4, 1));
    let old = dest.take().unwrap();
    let epoch = old.format_epoch();
    assert_ne!(epoch, 0);
    dest.put(generation, &sample(8, 2));
    assert!(!old.is_current());
    drop(old);
    let next = dest.take().unwrap();
    assert!(next.format_epoch() > epoch);
    assert!(next.is_current());
}

#[test]
fn source_plane_offset_changes_do_not_invalidate_a_delivered_format() {
    let dest = destination();
    let generation = dest.reset();
    dest.put(generation, &sample(4, 1));
    let first = dest.take().unwrap();
    let epoch = first.format_epoch();
    dest.put(generation, &sample_at_offset(4, 2, 64));
    assert!(first.is_current());
    drop(first);
    let next = dest.take().unwrap();
    assert_eq!(next.format_epoch(), epoch);
    assert_eq!(first_byte(&next), 2);
}

#[test]
fn wrong_target_is_rejected() {
    let dest = destination();
    let mut route = VideoSlotBinding {
        track_id: String::new(),
        participant: Uuid::nil(),
        kind: VideoKind::Camera,
        fence: None,
        destination: None,
    };
    assert!(dest.matches(&route));
    route.kind = VideoKind::Screen;
    assert!(!dest.matches(&route));
    route.kind = VideoKind::Camera;
    route.participant = Uuid::from_u128(1);
    assert!(!dest.matches(&route));
}

#[test]
fn revocation_invalidates_lease_and_rejects_new_samples() {
    let dest = destination();
    let generation = dest.reset();
    assert!(dest.put(generation, &sample(4, 1)));
    let lease = dest.take().unwrap();
    dest.revoke();
    assert!(!lease.is_current());
    assert!(!dest.put(generation, &sample(4, 2)));
    let sentinel = Arc::new(());
    let weak = Arc::downgrade(&sentinel);
    let waker_sentinel = Arc::clone(&sentinel);
    drop(sentinel);
    dest.set_waker(Some(Arc::new(move || {
        let _keep = &waker_sentinel;
    })));
    assert_eq!(weak.strong_count(), 0);
    drop(lease);
    assert!(dest.take().is_none());
}

#[test]
fn pts_and_lock_free_waker_survive_delivery() {
    gst::init().unwrap();
    let dest = Arc::new(destination());
    let generation = dest.reset();
    let woke = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let dest_for_waker = Arc::clone(&dest);
    let woke_for_waker = Arc::clone(&woke);
    dest.set_waker(Some(Arc::new(move || {
        // Reentering take() from the waker proves the mailbox lock is released first.
        let taken = dest_for_waker.take().expect("pending frame available");
        assert_eq!(taken.pts_ns(), Some(123_456_789));
        woke_for_waker.store(true, std::sync::atomic::Ordering::Relaxed);
    })));
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "NV12")
        .field("width", 4_i32)
        .field("height", 4_i32)
        .field("framerate", gst::Fraction::new(30, 1))
        .build();
    let info = video::VideoInfo::from_caps(&caps).unwrap();
    let mut buffer = gst::Buffer::with_size(info.size()).unwrap();
    {
        let buf_mut = buffer.get_mut().unwrap();
        buf_mut.set_pts(gst::ClockTime::from_nseconds(123_456_789));
        buf_mut.map_writable().unwrap().as_mut_slice().fill(7);
    }
    let samp = gst::Sample::builder().caps(&caps).buffer(&buffer).build();
    dest.put(generation, &samp);
    assert!(woke.load(std::sync::atomic::Ordering::Relaxed));
    dest.set_waker(None);
}

/// A clock that moves only when the test says.
fn stepped_clock() -> (ArrivalClock, Arc<Mutex<Instant>>) {
    let now = Arc::new(Mutex::new(Instant::now()));
    let read = Arc::clone(&now);
    (Arc::new(move || *read.lock().unwrap()), now)
}

fn counting_waker(dest: &CpuVideoDestination) -> Arc<std::sync::atomic::AtomicUsize> {
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&count);
    dest.set_waker(Some(Arc::new(move || {
        counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    })));
    count
}

#[test]
fn arrival_time_is_the_newest_frames_and_forgotten_on_reset_and_revocation() {
    let (clock, now) = stepped_clock();
    let dest = CpuVideoDestination::with_clock(
        VideoDestinationId::from_raw(1),
        VideoTarget {
            participant: Uuid::nil(),
            kind: VideoKind::Camera,
        },
        clock,
    );
    let generation = dest.reset();
    assert_eq!(dest.last_frame_at(), None);
    let first = *now.lock().unwrap();
    assert!(dest.put(generation, &sample(4, 1)));
    assert_eq!(dest.last_frame_at(), Some(first));
    // Arrival counts even while nobody takes: freshness is about the stream, not the host.
    let later = first + std::time::Duration::from_millis(2500);
    *now.lock().unwrap() = later;
    assert!(dest.put(generation, &sample(4, 2)));
    assert_eq!(dest.last_frame_at(), Some(later));
    // A frame refused for an old route doesn't refresh it.
    let next = dest.reset();
    assert_eq!(dest.last_frame_at(), None);
    assert!(!dest.put(generation, &sample(4, 3)));
    assert_eq!(dest.last_frame_at(), None);
    assert!(dest.put(next, &sample(4, 4)));
    assert_eq!(dest.last_frame_at(), Some(later));
    dest.revoke();
    assert_eq!(dest.last_frame_at(), None);
}

#[test]
fn a_revocation_wakes_the_host_once_and_then_never() {
    let dest = destination();
    let generation = dest.reset();
    let wakes = counting_waker(&dest);
    dest.revoke();
    assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert!(dest.is_revoked());
    assert!(!dest.put(generation, &sample(4, 1)));
    assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[test]
fn clearing_a_waker_leaves_one_installed_after_it() {
    let dest = destination();
    let first: Waker = Arc::new(|| {});
    dest.set_waker(Some(Arc::clone(&first)));
    let wakes = counting_waker(&dest);
    dest.clear_waker_if(&first);
    dest.reset();
    assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[test]
fn a_reset_wakes_the_host_so_it_lets_go_of_the_previous_route() {
    let dest = destination();
    let generation = dest.reset();
    dest.put(generation, &sample(4, 1));
    let shown = dest.take().unwrap();
    let wakes = counting_waker(&dest);
    let next = dest.reset();
    assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert_ne!(shown.generation(), dest.generation());
    assert_eq!(next, dest.generation());
}

#[test]
fn letting_a_lease_go_wakes_the_host_only_when_a_newer_frame_waits() {
    let dest = destination();
    let generation = dest.reset();
    let wakes = counting_waker(&dest);
    dest.put(generation, &sample(4, 1));
    let first = dest.take().unwrap();
    drop(first);
    // Nothing waited: no wake beyond the arrival's.
    assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 1);
    dest.put(generation, &sample(4, 2));
    let second = dest.take().unwrap();
    dest.put(generation, &sample(4, 3));
    assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 3);
    drop(second);
    assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 4);
    assert_eq!(first_byte(&dest.take().unwrap()), 3);
}

#[test]
fn packing_reads_the_decoders_layout_once_and_drops_its_padding() {
    let dest = destination();
    let generation = dest.reset();
    assert!(dest.put(generation, &sample_at_offset(4, 9, 64)));
    let lease = dest.take().unwrap();
    let packed = lease.pack_nv12().unwrap();
    assert_eq!(packed.size_px, [4, 4]);
    assert_eq!(packed.planes[0], vec![9; 16]);
    assert_eq!(packed.planes[1], vec![9; 8]);
}

#[test]
fn a_frame_that_is_not_nv12_is_refused() {
    gst::init().unwrap();
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "I420")
        .field("width", 4_i32)
        .field("height", 4_i32)
        .build();
    let info = video::VideoInfo::from_caps(&caps).unwrap();
    let buffer = gst::Buffer::with_size(info.size()).unwrap();
    let i420 = gst::Sample::builder().caps(&caps).buffer(&buffer).build();
    let dest = destination();
    let generation = dest.reset();
    assert!(!dest.put(generation, &i420));
    assert!(dest.take().is_none());
}

#[test]
fn at_most_two_samples_are_held_back_from_the_decoder() {
    let dest = destination();
    let generation = dest.reset();
    let samples: Vec<gst::Sample> = (0..4).map(|value| sample(4, value)).collect();
    let held = |samples: &[gst::Sample]| {
        // A sample someone else still references isn't writable.
        samples
            .iter()
            .filter(|sample| !sample.is_writable())
            .count()
    };
    dest.put(generation, &samples[0]);
    let lease = dest.take().unwrap();
    for sample in &samples[1..] {
        dest.put(generation, sample);
    }
    // The checked-out one and the newest waiting one; the others went back.
    assert_eq!(held(&samples), 2);
    drop(lease);
    assert_eq!(held(&samples), 1);
}
