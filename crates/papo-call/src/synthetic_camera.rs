//! A synthetic live camera for development and tests. It never stands in for a real camera: the
//! engine opens it only when a host's `MediaDevices::camera` returns it, and Papo's own hosts do
//! that only when explicitly asked (the desktop: its `synthetic-camera` feature together with
//! `PAPO_SYNTHETIC_CAMERA=1`). It goes through the same capture, preview, encoding and
//! transport as a real camera.
//!
//! Moving colour bars at 640×360 and 30 fps by default, paced by the clock as a camera is; a
//! larger, busier picture ([`SyntheticCamera`]) for proofs that need an encoder working for its
//! bitrate. Each frame's number is stamped where a decoder still reads it after lossy coding and
//! scaling: sixteen blocks across the top left, each 1/40 of the frame's width, dark for 0 and
//! light for 1, least significant bit first. [`synthetic_frame_number`] reads it back from a
//! delivered frame of any size.

use crate::Nv12Planes;
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_video as video;
use std::sync::atomic::{AtomicU16, Ordering};

/// The synthetic camera's frame rate.
pub const SYNTHETIC_CAMERA_FRAMES_PER_SECOND: u32 = 30;

/// What the synthetic camera shows.
#[derive(Clone, Copy, Debug)]
pub struct SyntheticCamera {
    pub width_px: u32,
    pub height_px: u32,
    pub detail: SyntheticDetail,
}

/// How hard the synthetic camera's picture is to encode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyntheticDetail {
    /// Colour bars scrolling sideways, for tests. Their noise patch doesn't compress: on it
    /// openh264 overshoots its target several times over unless it skips frames (measured).
    Bars,
    /// Still bars without the noise patch `Bars` carries (`smpte75`), only the frame stamp
    /// changing: a shared screen at rest, as most are (a document, a slide).
    Still,
    /// A moving zone plate, fine detail everywhere changing every frame: harder than a real
    /// scene, so an encoder spends all the bitrate it is given (measured: 2.5 Mb/s at 720p).
    Busy,
}

impl Default for SyntheticCamera {
    fn default() -> Self {
        Self {
            width_px: 640,
            height_px: 360,
            detail: SyntheticDetail::Bars,
        }
    }
}

const BITS: usize = 16;
/// The stamp's blocks are this fraction of the frame's width, and so is its distance from the
/// top left corner, clear of the frame's edge where coding artefacts gather.
const BLOCKS_PER_WIDTH: usize = 40;
/// Smaller blocks don't survive coding: a frame narrower than 160 px holds no number.
const MIN_BLOCK_PX: usize = 4;
const DARK: u8 = 16;
const LIGHT: u8 = 235;
const NEUTRAL_CHROMA: u8 = 128;

/// A new synthetic camera source of the default look, or `None` if GStreamer's test source is
/// missing.
#[must_use]
pub fn synthetic_camera() -> Option<gst::Element> {
    synthetic_camera_with(SyntheticCamera::default())
}

/// A new synthetic camera source showing `look`, or `None` if GStreamer's test source is missing.
#[must_use]
pub fn synthetic_camera_with(look: SyntheticCamera) -> Option<gst::Element> {
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "I420")
        .field("width", i32::try_from(look.width_px).ok()?)
        .field("height", i32::try_from(look.height_px).ok()?)
        .field(
            "framerate",
            gst::Fraction::new(i32::try_from(SYNTHETIC_CAMERA_FRAMES_PER_SECOND).ok()?, 1),
        )
        .build();
    let info = video::VideoInfo::from_caps(&caps).ok()?;
    let source = match look.detail {
        SyntheticDetail::Bars => gst::ElementFactory::make("videotestsrc")
            .property("is-live", true)
            .property_from_str("pattern", "smpte")
            .property("horizontal-speed", 4i32),
        SyntheticDetail::Still => gst::ElementFactory::make("videotestsrc")
            .property("is-live", true)
            .property_from_str("pattern", "smpte75"),
        SyntheticDetail::Busy => gst::ElementFactory::make("videotestsrc")
            .property("is-live", true)
            .property_from_str("pattern", "zone-plate")
            .property("kx2", 20i32)
            .property("ky2", 20i32)
            .property("kt", 1i32),
    }
    .build()
    .ok()?;
    let format = gst::ElementFactory::make("capsfilter")
        .property("caps", &caps)
        .build()
        .ok()?;
    let bin = gst::Bin::with_name("papo-synthetic-camera");
    bin.add_many([&source, &format]).ok()?;
    source.link(&format).ok()?;
    let output = format.static_pad("src")?;
    let next = AtomicU16::new(0);
    output.add_probe(gst::PadProbeType::BUFFER, move |_, probe| {
        if let Some(buffer) = probe.buffer_mut() {
            stamp(
                buffer.make_mut(),
                &info,
                next.fetch_add(1, Ordering::Relaxed),
            );
        }
        gst::PadProbeReturn::Ok
    });
    bin.add_pad(&gst::GhostPad::with_target(&output).ok()?)
        .ok()?;
    Some(bin.upcast())
}

/// The frame number stamped by [`synthetic_camera`], read from a delivered NV12 frame's planes;
/// `None` if the frame is too small to hold the stamp. It wraps after 65 535.
#[must_use]
pub fn synthetic_frame_number(frame: &Nv12Planes<'_>) -> Option<u16> {
    let stride = usize::try_from(frame.strides[0]).ok()?;
    let block = block_px(usize::try_from(frame.size_px[0]).ok()?);
    let height = usize::try_from(frame.size_px[1]).ok()?;
    if block < MIN_BLOCK_PX || height < 2 * block {
        return None;
    }
    let mut number = 0u16;
    for bit in 0..BITS {
        let x = block + bit * block + block / 2;
        let y = block + block / 2;
        let luma = *frame.planes[0].get(y * stride + x)?;
        if luma > (DARK / 2 + LIGHT / 2) {
            number |= 1 << bit;
        }
    }
    Some(number)
}

/// Writes `number` into an I420 frame's blocks: luma dark or light, chroma neutral.
fn stamp(buffer: &mut gst::BufferRef, info: &video::VideoInfo, number: u16) {
    use video::VideoFrameExt as _;
    let Ok(mut frame) = video::VideoFrameRef::from_buffer_ref_writable(buffer, info) else {
        return;
    };
    let strides: Vec<usize> = frame
        .plane_stride()
        .iter()
        .filter_map(|stride| usize::try_from(*stride).ok())
        .collect();
    let [luma_stride, u_stride, v_stride] = strides[..] else {
        return;
    };
    let Ok(width) = usize::try_from(info.width()) else {
        return;
    };
    let block = block_px(width);
    if let Ok(luma) = frame.plane_data_mut(0) {
        for bit in 0..BITS {
            let value = if number >> bit & 1 == 1 { LIGHT } else { DARK };
            fill(luma, luma_stride, block + bit * block, block, block, value);
        }
    }
    // Chroma is subsampled by two both ways.
    let width = BITS * block / 2;
    for (plane, stride) in [(1, u_stride), (2, v_stride)] {
        if let Ok(chroma) = frame.plane_data_mut(plane) {
            for row in 0..block / 2 {
                let start = (block / 2 + row) * stride + block / 2;
                if let Some(span) = chroma.get_mut(start..start + width) {
                    span.fill(NEUTRAL_CHROMA);
                }
            }
        }
    }
}

/// The stamp's block side in a frame `width` wide: even, so chroma covers it exactly.
fn block_px(width: usize) -> usize {
    (width / BLOCKS_PER_WIDTH) & !1
}

fn fill(plane: &mut [u8], stride: usize, left: usize, top: usize, size: usize, value: u8) {
    for row in top..top + size {
        let start = row * stride + left;
        if let Some(span) = plane.get_mut(start..start + size) {
            span.fill(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CpuVideoFrame, VideoColour};

    fn read_number(frame: &CpuVideoFrame) -> Option<u16> {
        synthetic_frame_number(&frame.planes().unwrap())
    }

    fn nv12(width: usize, height: usize, luma: impl Fn(usize, usize) -> u8) -> CpuVideoFrame {
        let mut bytes = vec![NEUTRAL_CHROMA; width * height * 3 / 2];
        for y in 0..height {
            for x in 0..width {
                bytes[y * width + x] = luma(x, y);
            }
        }
        CpuVideoFrame {
            width_px: u32::try_from(width).unwrap(),
            height_px: u32::try_from(height).unwrap(),
            offsets: [0, width * height],
            strides: [i32::try_from(width).unwrap(); 2],
            colour: VideoColour::of(&video::VideoColorimetry::new(
                video::VideoColorRange::Range16_235,
                video::VideoColorMatrix::Bt601,
                video::VideoTransferFunction::Bt709,
                video::VideoColorPrimaries::Smpte170m,
            )),
            pts_ns: None,
            bytes,
        }
    }

    #[test]
    fn a_stamped_number_reads_back_through_any_stride() {
        gst::init().unwrap();
        let caps = gst::Caps::builder("video/x-raw")
            .field("format", "I420")
            .field("width", 640i32)
            .field("height", 360i32)
            .build();
        let info = video::VideoInfo::from_caps(&caps).unwrap();
        let mut buffer = gst::Buffer::with_size(info.size()).unwrap();
        stamp(buffer.get_mut().unwrap(), &info, 0xA5C3);
        let map = buffer.map_readable().unwrap();
        // The I420 luma plane, as an NV12 frame would carry it.
        let luma = &map.as_slice()[..640 * 360];
        let frame = nv12(640, 360, |x, y| luma[y * 640 + x]);
        assert_eq!(read_number(&frame), Some(0xA5C3));
    }

    #[test]
    fn a_stamp_written_large_reads_back_after_scaling_down() {
        gst::init().unwrap();
        let caps = gst::Caps::builder("video/x-raw")
            .field("format", "I420")
            .field("width", 1280i32)
            .field("height", 720i32)
            .build();
        let info = video::VideoInfo::from_caps(&caps).unwrap();
        let mut buffer = gst::Buffer::with_size(info.size()).unwrap();
        stamp(buffer.get_mut().unwrap(), &info, 0x5A3C);
        let map = buffer.map_readable().unwrap();
        let luma = &map.as_slice()[..1280 * 720];
        // 320×180: every fourth pixel, as the ladder's lowest step receives it.
        let frame = nv12(320, 180, |x, y| luma[(y * 4) * 1280 + x * 4]);
        assert_eq!(read_number(&frame), Some(0x5A3C));
    }

    #[test]
    fn coding_noise_does_not_flip_a_bit() {
        let number: u16 = 0x0F0F;
        let frame = nv12(640, 360, |x, y| {
            let block = block_px(640);
            let inside =
                (block..2 * block).contains(&y) && (block..block * (BITS + 1)).contains(&x);
            if !inside {
                return 90;
            }
            let bit = (x - block) / block;
            // Off by up to 60 either way, as a strongly quantised block can be.
            if number >> bit & 1 == 1 {
                LIGHT - 60
            } else {
                DARK + 60
            }
        });
        assert_eq!(read_number(&frame), Some(number));
    }

    #[test]
    fn a_frame_too_small_for_the_stamp_has_no_number() {
        assert_eq!(read_number(&nv12(64, 16, |_, _| 0)), None);
    }

    #[test]
    fn the_source_moves_and_counts() {
        crate::init_gstreamer().unwrap();
        let pipeline = gst::Pipeline::new();
        let camera = synthetic_camera().unwrap();
        let sink = gstreamer_app::AppSink::builder().build();
        pipeline.add_many([&camera, sink.upcast_ref()]).unwrap();
        camera.link(&sink).unwrap();
        pipeline.set_state(gst::State::Playing).unwrap();
        let frames: Vec<Vec<u8>> = (0..3)
            .map(|_| {
                let sample = sink
                    .try_pull_sample(gst::ClockTime::from_seconds(2))
                    .unwrap();
                sample.buffer().unwrap().map_readable().unwrap().to_vec()
            })
            .collect();
        pipeline.set_state(gst::State::Null).unwrap();
        let luma = |frame: &[u8]| nv12(640, 360, |x, y| frame[y * 640 + x]);
        let numbers: Vec<_> = frames
            .iter()
            .map(|frame| read_number(&luma(frame)))
            .collect();
        assert_eq!(numbers, [Some(0), Some(1), Some(2)]);
        // Outside the stamp the picture itself changes from frame to frame.
        let below = 640 * 100..640 * 101;
        assert_ne!(frames[0][below.clone()], frames[2][below]);
    }
}
