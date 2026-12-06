//! A call's video on screen (`docs/design.md` §17.2, §17.4, §17.7): one presenter per video
//! destination (a person's camera or screen, or your own camera's preview), drawing its frames
//! into one Rune surface that every view of that video shares (a tile, the floating video, the
//! call viewer). Owns the hand-off from `papo-call`'s destination to the surface: frames come
//! when the destination says, are packed on the process's packer thread (`packer`) and pushed
//! there; nothing polls or redraws while no frame comes.
//!
//! Delivery is bounded at every step: the destination keeps the newest decoded frame and one
//! checked out, the packer packs only the newest, and the surface keeps only the newest packed.
//! A frame is shown only while it belongs to the destination's current route, and a new route
//! (another publication of the same person, a recycled server slot) clears what the previous
//! one left, so no tile ever shows someone else's picture or a stale one from before. Letting
//! the presenter go stops its frames at once; revoking the destination is its binding's (the
//! SDK's).
//!
//! What to show where, which videos to receive and when a picture counts as stuck are the
//! views' and the call's; how frames are decoded is `papo-call`'s.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Instant;

use papo_call::{CpuVideoDestination, CpuVideoFrameLease, Nv12Planes, PackedNv12};
use papo_sdk::VideoDestination;
use rune::NativeSurface;

use crate::packer::{self, PackJob};
use crate::video_surface::byte_frame;

/// A frame pushed to the surface, for measurements: when it arrived from the decoder and when
/// it was handed to Rune, which reports when it was drawn under the same `frame_id`
/// (`NativeSurface::set_observer`).
#[derive(Clone, Copy, Debug)]
pub struct PushedFrame {
    /// The id the frame was pushed with; increasing per presenter.
    pub frame_id: u64,
    /// Its width and height in pixels, as pushed.
    pub size_px: [u32; 2],
    /// When the destination received it.
    pub arrived_at: Instant,
    /// When it was handed to the surface.
    pub pushed_at: Instant,
}

/// Told of every frame pushed, on the packer's thread.
pub type PushObserver = Arc<dyn Fn(PushedFrame) + Send + Sync>;

/// One video destination drawn into one surface.
pub struct CallVideo {
    destination: Arc<CpuVideoDestination>,
    relay: Arc<Relay>,
    /// The waker this presenter installed, so letting go removes only its own.
    waker: Arc<dyn Fn() + Send + Sync>,
}

impl CallVideo {
    /// Presents `destination`'s frames. The presenter takes the destination's waker: a
    /// destination has one presenter.
    #[must_use]
    pub fn new(destination: Arc<CpuVideoDestination>) -> CallVideo {
        let relay = Arc::new(Relay {
            destination: Arc::downgrade(&destination),
            surface: NativeSurface::new(),
            queued: AtomicBool::new(false),
            shown: Mutex::new(Shown {
                attached: true,
                generation: None,
                next_frame_id: 1,
            }),
            shown_generation: std::sync::atomic::AtomicU64::new(NO_PICTURE),
            shown_size: std::sync::atomic::AtomicU64::new(0),
            observer: Mutex::new(None),
        });
        let woken = Arc::clone(&relay);
        let waker: Arc<dyn Fn() + Send + Sync> = Arc::new(move || woken.request());
        destination.set_waker(Some(Arc::clone(&waker)));
        // Frames may already wait (a destination bound before its presenter).
        relay.request();
        CallVideo {
            destination,
            relay,
            waker,
        }
    }

    /// The destination to bind (the SDK's `bind_video` or `bind_local_preview`).
    #[must_use]
    pub fn destination(&self) -> Arc<dyn VideoDestination> {
        Arc::clone(&self.destination) as Arc<dyn VideoDestination>
    }

    /// The surface the video draws into; its clones share its frames.
    #[must_use]
    pub fn surface(&self) -> &NativeSurface {
        &self.relay.surface
    }

    /// When the newest frame of the current route arrived (`None` before the first and after
    /// a new route starts): how fresh the picture is, read without taking a frame.
    #[must_use]
    pub fn last_frame_at(&self) -> Option<Instant> {
        self.destination.last_frame_at()
    }

    /// Whether the surface holds a frame of the destination's current route: what a view may
    /// draw. Read synchronously against the destination, so a new route or a revocation hides
    /// the picture at once, before the packer clears the surface. The window's poll compares
    /// it, so a tile turns from avatar to picture (and back) without redrawing per frame.
    #[must_use]
    pub fn has_picture(&self) -> bool {
        let shown = self.relay.shown_generation.load(Ordering::Acquire);
        shown != NO_PICTURE
            && !self.destination.is_revoked()
            && shown == self.destination.generation()
    }

    /// The width over the height of the picture [`CallVideo::has_picture`] says may be drawn, as
    /// the frame shown was packed; `None` while there is none. What a tile is shaped by.
    #[must_use]
    pub fn picture_aspect(&self) -> Option<f32> {
        if !self.has_picture() {
            return None;
        }
        let packed = self.relay.shown_size.load(Ordering::Acquire);
        let (width, height) = (packed >> 32, packed & u64::from(u32::MAX));
        #[expect(
            clippy::cast_precision_loss,
            reason = "a frame's sides, far below f32's exact integers"
        )]
        (height > 0).then(|| width as f32 / height as f32)
    }

    /// Mirrors the picture at draw time, for your own camera (§17.2 "Your camera").
    pub fn set_mirrored(&self, mirrored: bool) {
        self.relay.surface.set_mirrored(mirrored);
    }

    /// Tells `observer` of every frame pushed from now on (measurements; the app installs none).
    pub fn observe(&self, observer: PushObserver) {
        *lock(&self.relay.observer) = Some(observer);
    }
}

impl Drop for CallVideo {
    fn drop(&mut self) {
        self.destination.clear_waker_if(&self.waker);
        // Under the lock a push either finished already (and is cleared below) or won't start.
        lock(&self.relay.shown).attached = false;
        self.relay.surface.clear();
    }
}

/// What the surface shows, guarded so a push and a detach never interleave.
struct Shown {
    attached: bool,
    /// The route generation of the frame on the surface, if any.
    generation: Option<u64>,
    next_frame_id: u64,
}

/// `Relay::shown_generation` while the surface holds nothing.
const NO_PICTURE: u64 = u64::MAX;

/// The presenter's side that the destination's waker and the packer reach.
struct Relay {
    // Weak: the destination holds the waker, which holds this.
    destination: Weak<CpuVideoDestination>,
    surface: NativeSurface,
    /// Waiting on the packer's queue.
    queued: AtomicBool,
    shown: Mutex<Shown>,
    /// `Shown::generation` for readers that don't take the lock; [`NO_PICTURE`] for none.
    shown_generation: std::sync::atomic::AtomicU64,
    /// The shown frame's width (high half) and height (low half), set with `shown_generation`.
    shown_size: std::sync::atomic::AtomicU64,
    observer: Mutex<Option<PushObserver>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Relay {
    /// The destination has something new: queue this relay once.
    fn request(self: &Arc<Self>) {
        if !self.queued.swap(true, Ordering::AcqRel) {
            packer::queue(Arc::clone(self) as Arc<dyn PackJob>);
        }
    }

    /// Packs and pushes `lease`'s frame if it is still the current route's.
    fn show(&self, lease: &CpuVideoFrameLease) {
        let packed = match lease.with_planes(pack_even) {
            Ok(Ok(packed)) => packed,
            Ok(Err(error)) | Err(error) => {
                log::debug!("A call video frame wasn't drawn: {error}");
                // Even unshown, the frame says a new route began.
                self.forget_previous_route(lease.generation());
                return;
            }
        };
        let frame = byte_frame(packed);
        let size_px = [frame.width, frame.height];
        let frame_id = {
            let mut shown = lock(&self.shown);
            if !shown.attached || !lease.is_current() {
                return;
            }
            let frame_id = shown.next_frame_id;
            shown.next_frame_id += 1;
            if let Err(error) = self.surface.push_bytes(frame, frame_id) {
                log::debug!("A call video frame wasn't drawn: {error}");
                drop(shown);
                self.forget_previous_route(lease.generation());
                return;
            }
            shown.generation = Some(lease.generation());
            // The size before the generation: a reader that sees the generation sees its size.
            self.shown_size.store(
                (u64::from(size_px[0]) << 32) | u64::from(size_px[1]),
                Ordering::Release,
            );
            self.shown_generation
                .store(lease.generation(), Ordering::Release);
            frame_id
        };
        let observer = lock(&self.observer).clone();
        if let Some(observer) = observer {
            observer(PushedFrame {
                frame_id,
                size_px,
                arrived_at: lease.arrived_at(),
                pushed_at: Instant::now(),
            });
        }
    }

    /// The destination was revoked: what it showed goes.
    fn forget_all(&self) {
        let mut shown = lock(&self.shown);
        shown.generation = None;
        self.shown_generation.store(NO_PICTURE, Ordering::Release);
        self.surface.clear();
    }

    /// If the route changed since the shown frame, that frame goes.
    fn forget_previous_route(&self, current: u64) {
        let mut shown = lock(&self.shown);
        if shown.generation.is_some_and(|shown| shown != current) {
            shown.generation = None;
            self.shown_generation.store(NO_PICTURE, Ordering::Release);
            self.surface.clear();
        }
    }
}

impl PackJob for Relay {
    fn pack_latest(&self) {
        self.queued.store(false, Ordering::Release);
        if !lock(&self.shown).attached {
            return;
        }
        let Some(destination) = self.destination.upgrade() else {
            return;
        };
        if destination.is_revoked() {
            self.forget_all();
            return;
        }
        match destination.take() {
            // Letting the lease go after the push wakes the relay again if a newer frame came.
            Some(lease) => self.show(&lease),
            None => self.forget_previous_route(destination.generation()),
        }
    }
}

/// `planes` packed at an even size, which Rune's NV12 needs: an odd last column or row (a rare
/// screen size) is left out rather than converted on the CPU.
fn pack_even(planes: &Nv12Planes<'_>) -> Result<PackedNv12, papo_call::VideoPixelsError> {
    let [width, height] = planes.size_px;
    Nv12Planes {
        size_px: [width & !1, height & !1],
        planes: planes.planes,
        strides: planes.strides,
        colour: planes.colour,
    }
    .pack()
}

#[cfg(test)]
impl CallVideo {
    /// Hands the presenter one blank `width` × `height` frame on a new route, as the engine's
    /// decoder would, and waits until it shows.
    pub(crate) fn show_test_frame(&self, width: i32, height: i32) {
        gstreamer::init().expect("GStreamer");
        let caps = gstreamer::Caps::builder("video/x-raw")
            .field("format", "NV12")
            .field("width", width)
            .field("height", height)
            .field("colorimetry", "bt709")
            .build();
        let info = gstreamer_video::VideoInfo::from_caps(&caps).expect("NV12 caps");
        let buffer = gstreamer::Buffer::with_size(info.size()).expect("a buffer");
        let sample = gstreamer::Sample::builder()
            .caps(&caps)
            .buffer(&buffer)
            .build();
        let route = self.destination.start_route();
        assert!(self.destination.offer(route, &sample), "frame taken");
        let until = Instant::now() + std::time::Duration::from_secs(5);
        while !self.has_picture() {
            assert!(Instant::now() < until, "the frame never showed");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// A new route with no frame yet: the picture is gone, as when its video stops being
    /// received.
    pub(crate) fn drop_test_picture(&self) {
        self.destination.start_route();
    }
}

#[cfg(test)]
#[path = "call_video_tests.rs"]
mod tests;
