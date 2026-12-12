//! Animated pictures for fixed-size uploads (profile photo, banner, server image, emoji): every
//! frame turned and cropped like a still, covering the target, and written again as a looping
//! GIF with its frame delays, the only animated format the backend keeps. Still pictures and the
//! keep-list rewrite stay in `pixels` and `container`.

use std::io::{BufRead, Seek};

use image::{
    AnimationDecoder, DynamicImage, Frame, ImageDecoder, Limits, RgbaImage,
    codecs::{
        gif::{GifDecoder, GifEncoder, Repeat},
        png::PngDecoder,
        webp::WebPDecoder,
    },
    imageops::FilterType,
};

use super::{
    CropRect, FixedImage, FixedUpload, ImageFormat, error::ImageError, pixels, sniff::Container,
};

/// Most frames an animation may have.
const MAX_FRAMES: usize = 1000;
/// Most pixels all frames together may decode to.
const MAX_ANIMATION_PIXELS: u64 = 64_000_000;
/// Smallest long side an animation is shrunk to while it does not fit the byte cap, in pixels.
const FLOOR_SIDE: u32 = 64;
/// The GIF encoder's quantization speed (1 best, 30 fastest).
const ENCODER_SPEED: i32 = 10;

/// Re-encodes an animation for `target`: turned by `quarter_turns`, cropped to `crop` (in the
/// turned picture), covering the target's size and shrunk until it fits its byte cap.
/// # Errors
/// [`ImageError::TooLarge`] past the frame or pixel limits, or when even the smallest size does
/// not fit; [`ImageError::InvalidEdit`] for a crop outside the picture; decode failures.
pub(super) fn fixed<R: BufRead + Seek>(
    src: &mut R,
    container: Container,
    target: FixedImage,
    quarter_turns: u8,
    crop: Option<CropRect>,
) -> Result<FixedUpload, ImageError> {
    // The editor crops the picture as shown, which is the frames turned upright.
    let (_, _, orientation) = pixels::headers(&mut *src, container.format())?;
    super::rewind(src)?;
    let frames = frames(src, container)?
        .into_iter()
        .map(|(pixels, delay)| {
            let mut upright = DynamicImage::ImageRgba8(pixels);
            upright.apply_orientation(orientation);
            let edited = pixels::edit(upright, quarter_turns, crop)?;
            Ok((edited, delay))
        })
        .collect::<Result<Vec<_>, ImageError>>()?;
    let (mut width, mut height) = target.size();
    loop {
        let bytes = encode(&frames, width, height)?;
        if bytes.len() <= target.max_bytes() {
            return Ok(FixedUpload {
                bytes,
                format: ImageFormat::Gif,
            });
        }
        if width.max(height) <= FLOOR_SIDE {
            return Err(ImageError::TooLarge);
        }
        // Same ratio, three quarters the size: a banner stays 3 : 1.
        width = (width * 3 / 4).max(1);
        height = (height * 3 / 4).max(1);
    }
}

/// Every frame, composed on the full canvas, with its delay; within the frame and pixel limits.
fn frames<R: BufRead + Seek>(
    src: &mut R,
    container: Container,
) -> Result<Vec<(RgbaImage, image::Delay)>, ImageError> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ANIMATION_PIXELS * 4);
    let decoded = match container {
        Container::Gif => {
            let mut decoder = GifDecoder::new(src).map_err(pixels::convert)?;
            decoder.set_limits(limits).map_err(pixels::convert)?;
            decoder.into_frames()
        }
        Container::Png => {
            let mut decoder = PngDecoder::new(src).map_err(pixels::convert)?;
            decoder.set_limits(limits).map_err(pixels::convert)?;
            decoder.apng().map_err(pixels::convert)?.into_frames()
        }
        Container::Webp => {
            let mut decoder = WebPDecoder::new(src).map_err(pixels::convert)?;
            decoder.set_limits(limits).map_err(pixels::convert)?;
            decoder.into_frames()
        }
        Container::Jpeg => return Err(ImageError::Malformed),
    };
    let mut frames = Vec::new();
    let mut total_pixels = 0_u64;
    for frame in decoded {
        let frame = frame.map_err(pixels::convert)?;
        let (width, height) = frame.buffer().dimensions();
        total_pixels = total_pixels.saturating_add(u64::from(width) * u64::from(height));
        if frames.len() >= MAX_FRAMES || total_pixels > MAX_ANIMATION_PIXELS {
            return Err(ImageError::TooLarge);
        }
        let delay = frame.delay();
        frames.push((frame.into_buffer(), delay));
    }
    if frames.is_empty() {
        return Err(ImageError::Malformed);
    }
    Ok(frames)
}

/// The frames covering `width` × `height` (centred), as a looping GIF.
fn encode(
    frames: &[(DynamicImage, image::Delay)],
    width: u32,
    height: u32,
) -> Result<Vec<u8>, ImageError> {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new_with_speed(&mut bytes, ENCODER_SPEED);
        encoder
            .set_repeat(Repeat::Infinite)
            .map_err(pixels::convert)?;
        for (picture, delay) in frames {
            let covered = picture
                .resize_to_fill(width, height, FilterType::Lanczos3)
                .to_rgba8();
            encoder
                .encode_frame(Frame::from_parts(covered, 0, 0, *delay))
                .map_err(pixels::convert)?;
        }
    }
    Ok(bytes)
}
