//! Bounded CPU frame delivery and route/format validity; decoding remains in receive_video.
//!
//! A destination keeps the newest decoded sample as GStreamer handed it, uncopied: the host
//! packs it once, from the mapped buffer, when it takes it ([`CpuVideoFrameLease::pack_nv12`]),
//! so a frame nobody takes is never copied. At most two samples are held at a time: the one
//! waiting and the one checked out. When each frame arrived is kept for the host's freshness
//! check ([`CpuVideoDestination::last_frame_at`]). Drawing and its thread belong to the host.

use crate::{Nv12Planes, PackedNv12, VideoColour, VideoPixelsError};
use gstreamer as gst;
use gstreamer_video as video;
use papo_sdk::{VideoDestination, VideoDestinationId, VideoSlotBinding, VideoTarget};
use std::{
    any::Any,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

/// Owned NV12 frame. Offsets and strides are in bytes and describe the actual buffer layout.
pub struct CpuVideoFrame {
    /// Width in pixels.
    pub width_px: u32,
    /// Height in pixels.
    pub height_px: u32,
    /// Byte offsets for the Y and UV planes.
    pub offsets: [usize; 2],
    /// Row strides for the Y and UV planes.
    pub strides: [i32; 2],
    /// Matrix, range and transfer from the stream's caps. The CPU path preserves source
    /// orientation.
    pub colour: VideoColour,
    /// Presentation timestamp in nanoseconds from GStreamer, if present.
    pub pts_ns: Option<u64>,
    /// Frame bytes including any per-plane padding.
    pub bytes: Vec<u8>,
}

/// What, when it changes, makes earlier frames of a destination unusable as they are.
#[derive(PartialEq, Eq)]
struct Format {
    width_px: u32,
    height_px: u32,
    colour: VideoColour,
    plane_bytes: [usize; 2],
    strides: [i32; 2],
}

/// A decoded sample as it arrived, with what its caps say.
struct Pending {
    sample: gst::Sample,
    info: video::VideoInfo,
    colour: VideoColour,
    arrived_at: Instant,
}

/// The monotonic clock arrivals are read on; injected so tests never read the real one.
pub type ArrivalClock = Arc<dyn Fn() -> Instant + Send + Sync>;

type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Mailbox {
    generation: u64,
    revoked: bool,
    format_epoch: u64,
    format: Option<Format>,
    pending: Option<Pending>,
    in_flight: bool,
    /// When the newest frame of this generation arrived; `None` until one has.
    last_frame_at: Option<Instant>,
    waker: Option<Waker>,
}

fn lock(mailbox: &Mutex<Mailbox>) -> MutexGuard<'_, Mailbox> {
    mailbox
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A participant-keyed, latest-wins destination with one outstanding frame lease.
///
/// The waker runs, outside the mailbox lock and on whichever thread caused it, whenever the
/// host has something new to do: a frame arrived, a lease was let go while a newer frame
/// waited, or the route was reset (its earlier frames are no longer current).
pub struct CpuVideoDestination {
    id: VideoDestinationId,
    target: VideoTarget,
    mailbox: Arc<Mutex<Mailbox>>,
    clock: ArrivalClock,
}

impl CpuVideoDestination {
    /// Creates an empty destination for a stable ID and immutable video target.
    pub fn new(id: VideoDestinationId, target: VideoTarget) -> Self {
        Self::with_clock(id, target, Arc::new(Instant::now))
    }

    /// As [`Self::new`], reading arrival times on `clock`.
    pub fn with_clock(id: VideoDestinationId, target: VideoTarget, clock: ArrivalClock) -> Self {
        Self {
            id,
            target,
            mailbox: Arc::default(),
            clock,
        }
    }

    /// Installs or clears a notification callback invoked outside the mailbox lock when there is
    /// something new to take or the route was reset.
    pub fn set_waker(&self, waker: Option<Waker>) {
        let (old, rejected) = {
            let mut state = lock(&self.mailbox);
            if state.revoked {
                (None, waker)
            } else {
                (std::mem::replace(&mut state.waker, waker), None)
            }
        };
        drop(old);
        drop(rejected);
    }

    /// Takes the newest pending frame if no lease is outstanding.
    pub fn take(&self) -> Option<CpuVideoFrameLease> {
        let mut state = lock(&self.mailbox);
        if state.revoked || state.in_flight {
            return None;
        }
        let pending = state.pending.take()?;
        state.in_flight = true;
        Some(CpuVideoFrameLease {
            pending,
            mailbox: Arc::clone(&self.mailbox),
            generation: state.generation,
            format_epoch: state.format_epoch,
        })
    }

    /// The route's generation: it changes when the route is reset, so a frame taken earlier
    /// (its lease carries its generation) belongs to a previous route.
    pub fn generation(&self) -> u64 {
        lock(&self.mailbox).generation
    }

    /// Whether the destination was revoked: nothing it held is to be shown any more.
    pub fn is_revoked(&self) -> bool {
        lock(&self.mailbox).revoked
    }

    /// Clears the waker if it is still `waker`, so a host letting go of its waker never
    /// removes one installed after it.
    pub fn clear_waker_if(&self, waker: &Waker) {
        let old = {
            let mut state = lock(&self.mailbox);
            if state
                .waker
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, waker))
            {
                state.waker.take()
            } else {
                None
            }
        };
        drop(old);
    }

    /// When the newest frame of the current route arrived, read on this destination's clock;
    /// `None` before the first one, after a reset and once revoked.
    pub fn last_frame_at(&self) -> Option<Instant> {
        lock(&self.mailbox).last_frame_at
    }

    /// The CPU destination behind a host destination the SDK carried, if that is what it is.
    pub(crate) fn of(destination: &dyn VideoDestination) -> Option<&Self> {
        destination.as_any().downcast_ref()
    }

    pub(crate) fn matches(&self, route: &VideoSlotBinding) -> bool {
        self.target.participant == route.participant && self.target.kind == route.kind
    }

    /// Starts a new route: the waiting frame and earlier leases stop being current, and the
    /// host is woken to let go of what it shows of the previous route.
    pub(crate) fn reset(&self) -> u64 {
        let (generation, dropped, wake) = {
            let mut state = lock(&self.mailbox);
            let dropped = state.pending.take();
            state.last_frame_at = None;
            match state.generation.checked_add(1) {
                Some(generation) => state.generation = generation,
                None => state.revoked = true,
            }
            (state.generation, dropped, state.waker.clone())
        };
        drop(dropped);
        if let Some(wake) = wake {
            wake();
        }
        generation
    }

    /// Offers `sample` (NV12) as the newest frame of route `generation`; returns whether it
    /// was kept.
    pub(crate) fn put(&self, generation: u64, sample: &gst::Sample) -> bool {
        {
            let state = lock(&self.mailbox);
            if state.revoked || state.generation != generation {
                return false;
            }
        }
        let arrived = (self.clock)();
        let Some((format, pending)) = read_format(sample, arrived) else {
            return false;
        };
        let (replaced, wake) = {
            let mut state = lock(&self.mailbox);
            if state.revoked || state.generation != generation {
                return false;
            }
            if state.format.as_ref() != Some(&format) {
                let Some(epoch) = state.format_epoch.checked_add(1) else {
                    state.revoked = true;
                    let dropped = state.pending.take();
                    drop(state);
                    drop(dropped);
                    return false;
                };
                state.format_epoch = epoch;
                state.format = Some(format);
            }
            let replaced = state.pending.replace(pending);
            state.last_frame_at = Some(arrived);
            (replaced, state.waker.clone())
        };
        // A replaced sample goes back to its decoder's pool outside the lock.
        drop(replaced);
        if let Some(wake) = wake {
            wake();
        }
        true
    }
}

#[cfg(feature = "test-support")]
impl CpuVideoDestination {
    /// Starts a new route, as the engine does when it binds the destination; returns its
    /// generation.
    pub fn start_route(&self) -> u64 {
        self.reset()
    }

    /// Offers `sample` (NV12) for route `generation`, as the engine's decoder does; returns
    /// whether it was kept.
    pub fn offer(&self, generation: u64, sample: &gst::Sample) -> bool {
        self.put(generation, sample)
    }
}

/// `sample`'s format and the sample as it will wait; `None` for a sample that isn't readable
/// NV12.
fn read_format(sample: &gst::Sample, arrived_at: Instant) -> Option<(Format, Pending)> {
    use video::VideoFrameExt as _;
    let info = video::VideoInfo::from_caps(sample.caps()?).ok()?;
    if info.format() != video::VideoFormat::Nv12 {
        return None;
    }
    // Mapping system memory copies nothing: it reads the layout the decoder actually wrote.
    let mapped = video::VideoFrameRef::from_buffer_ref_readable(sample.buffer()?, &info).ok()?;
    let strides = mapped.plane_stride();
    let (&y_stride, &uv_stride) = (strides.first()?, strides.get(1)?);
    let (y, uv) = (mapped.plane_data(0).ok()?, mapped.plane_data(1).ok()?);
    let colour = VideoColour::of(&info.colorimetry());
    let format = Format {
        width_px: info.width(),
        height_px: info.height(),
        colour,
        plane_bytes: [y.len(), uv.len()],
        strides: [y_stride, uv_stride],
    };
    drop(mapped);
    Some((
        format,
        Pending {
            sample: sample.clone(),
            info,
            colour,
            arrived_at,
        },
    ))
}

impl VideoDestination for CpuVideoDestination {
    fn id(&self) -> VideoDestinationId {
        self.id
    }
    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }
    fn revoke(&self) {
        let (pending, waker) = {
            let mut state = lock(&self.mailbox);
            state.revoked = true;
            state.last_frame_at = None;
            (state.pending.take(), state.waker.take())
        };
        drop(pending);
        // Told once more, so the host takes down what it shows of this destination.
        if let Some(wake) = waker {
            wake();
        }
    }
}

/// A checked-out frame, still in its decoder's buffer. Dropping it permits the next checkout
/// and wakes the host if a newer frame is waiting.
pub struct CpuVideoFrameLease {
    pending: Pending,
    mailbox: Arc<Mutex<Mailbox>>,
    generation: u64,
    format_epoch: u64,
}

impl CpuVideoFrameLease {
    /// Whether the frame still belongs to the active route and format.
    pub fn is_current(&self) -> bool {
        let state = lock(&self.mailbox);
        !state.revoked
            && state.generation == self.generation
            && state.format_epoch == self.format_epoch
    }

    /// Nonzero, monotonically increasing format epoch for this destination.
    pub fn format_epoch(&self) -> u64 {
        self.format_epoch
    }

    /// The route generation the frame belongs to ([`CpuVideoDestination::generation`]).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// When the frame arrived, on its destination's clock.
    pub fn arrived_at(&self) -> Instant {
        self.pending.arrived_at
    }

    /// Width and height in pixels.
    pub fn size_px(&self) -> [u32; 2] {
        [self.pending.info.width(), self.pending.info.height()]
    }

    /// Matrix, range and transfer from the stream's caps.
    pub fn colour(&self) -> VideoColour {
        self.pending.colour
    }

    /// Presentation timestamp in nanoseconds from GStreamer, if present.
    pub fn pts_ns(&self) -> Option<u64> {
        self.pending
            .sample
            .buffer()
            .and_then(gst::BufferRef::pts)
            .map(gst::ClockTime::nseconds)
    }

    /// Runs `read` on the frame's planes where the decoder wrote them, mapped for reading.
    ///
    /// # Errors
    /// [`VideoPixelsError::InvalidLayout`] when the buffer can't be mapped as NV12.
    pub fn with_planes<R>(
        &self,
        read: impl FnOnce(&Nv12Planes<'_>) -> R,
    ) -> Result<R, VideoPixelsError> {
        use video::VideoFrameExt as _;
        let invalid = VideoPixelsError::InvalidLayout;
        let buffer = self.pending.sample.buffer().ok_or(invalid)?;
        let mapped = video::VideoFrameRef::from_buffer_ref_readable(buffer, &self.pending.info)
            .map_err(|_| invalid)?;
        let strides = mapped.plane_stride();
        let planes = Nv12Planes {
            size_px: self.size_px(),
            planes: [
                mapped.plane_data(0).map_err(|_| invalid)?,
                mapped.plane_data(1).map_err(|_| invalid)?,
            ],
            strides: [
                *strides.first().ok_or(invalid)?,
                *strides.get(1).ok_or(invalid)?,
            ],
            colour: self.pending.colour,
        };
        Ok(read(&planes))
    }

    /// The frame's planes packed tightly: the one copy the CPU path makes before the host
    /// uploads them.
    ///
    /// # Errors
    /// [`VideoPixelsError`] when the buffer can't be read as NV12 or packing fails.
    pub fn pack_nv12(&self) -> Result<PackedNv12, VideoPixelsError> {
        self.with_planes(|planes| planes.pack())?
    }

    /// An owned copy of the frame as the decoder laid it out, for checks that keep it.
    ///
    /// # Errors
    /// [`VideoPixelsError`] when the buffer can't be read as NV12 or the copy can't be made.
    pub fn to_frame(&self) -> Result<CpuVideoFrame, VideoPixelsError> {
        let pts_ns = self.pts_ns();
        self.with_planes(|planes| {
            let [y, uv] = planes.planes;
            let size = y
                .len()
                .checked_add(uv.len())
                .ok_or(VideoPixelsError::OutputTooLarge)?;
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(size)
                .map_err(|_| VideoPixelsError::OutputTooLarge)?;
            bytes.extend_from_slice(y);
            bytes.extend_from_slice(uv);
            Ok(CpuVideoFrame {
                width_px: planes.size_px[0],
                height_px: planes.size_px[1],
                offsets: [0, y.len()],
                strides: planes.strides,
                colour: planes.colour,
                pts_ns,
                bytes,
            })
        })?
    }
}

impl Drop for CpuVideoFrameLease {
    fn drop(&mut self) {
        let wake = {
            let mut state = lock(&self.mailbox);
            state.in_flight = false;
            let waiting = !state.revoked && state.pending.is_some();
            if waiting { state.waker.clone() } else { None }
        };
        if let Some(wake) = wake {
            wake();
        }
    }
}

#[cfg(test)]
#[path = "cpu_video_tests.rs"]
mod tests;
