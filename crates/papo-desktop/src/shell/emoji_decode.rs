//! A custom emoji's image decoded off the UI thread (`docs/design.md` §9, Emoji): its first
//! frame, fitted within [`DECODE_MAX_PX`] square, with whether more frames follow; and an
//! animated one's animation, which Rune decodes to the same size and steps as it draws it, on
//! screen only.
//!
//! Owns the decoding; which emoji are decoded, and when, is `emoji_images`'.

use std::time::Duration;

use image::AnimationDecoder;
use rune::Pixels;

use crate::emoji_images::{DECODE_MAX_PX, Moving, Still};

/// The largest emoji image decoded, in pixels a side: the server's emoji are at most 256 KiB,
/// so anything larger is not one to draw.
const DECODE_LIMIT_PX: u32 = 4096;

/// How often a decoding animation is looked at.
const DECODE_POLL: Duration = Duration::from_millis(8);

/// An emoji's first frame, fitted within [`DECODE_MAX_PX`] square, and whether it is
/// animated. None when it doesn't decode or is larger than [`DECODE_LIMIT_PX`].
pub(super) fn still(bytes: &[u8]) -> Option<Still> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(DECODE_LIMIT_PX);
    limits.max_image_height = Some(DECODE_LIMIT_PX);
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let format = reader.format()?;
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return None;
    }
    let image = if width > DECODE_MAX_PX || height > DECODE_MAX_PX {
        image.resize(
            DECODE_MAX_PX,
            DECODE_MAX_PX,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        image
    };
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let pixels = Pixels::new();
    pixels.set(width, height, rgba.into_raw());
    #[expect(
        clippy::cast_precision_loss,
        reason = "image sides are at most DECODE_MAX_PX"
    )]
    let aspect = width as f32 / height as f32;
    Some(Still {
        pixels,
        aspect,
        animated: animated(bytes, format),
    })
}

/// Whether `bytes`, an image in `format` whose first frame decoded, hold more frames: a GIF
/// with a second frame, an APNG, an animated WebP.
fn animated(bytes: &[u8], format: image::ImageFormat) -> bool {
    let cursor = std::io::Cursor::new(bytes);
    match format {
        image::ImageFormat::Gif => image::codecs::gif::GifDecoder::new(cursor)
            .is_ok_and(|decoder| decoder.into_frames().take(2).flatten().count() == 2),
        image::ImageFormat::Png => image::codecs::png::PngDecoder::new(cursor)
            .and_then(|decoder| decoder.is_apng())
            .unwrap_or(false),
        image::ImageFormat::WebP => image::codecs::webp::WebPDecoder::new(cursor)
            .is_ok_and(|decoder| decoder.has_animation()),
        _ => false,
    }
}

/// An emoji's animation, decoded by `images` within [`DECODE_MAX_PX`] square at `scale`
/// device pixels a point; none when it decodes as a single frame or not at all.
pub(super) async fn moving(
    images: &rune::ImageCache,
    bytes: std::sync::Arc<[u8]>,
    scale: f32,
) -> Option<Moving> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "DECODE_MAX_PX is a small whole number"
    )]
    let side_pt = DECODE_MAX_PX as f32 / scale.max(1.0);
    let image = images.load_scaled_with_limits(
        bytes,
        side_pt,
        scale.max(1.0),
        super::media_jobs::streaming_animation_limits(),
    );
    while !image.is_ready() {
        tokio::time::sleep(DECODE_POLL).await;
    }
    image.is_animated().then(|| Moving {
        pixels: image.pixels().clone(),
        bytes: u64::try_from(image.decoded_bytes()).unwrap_or(u64::MAX),
    })
}

#[cfg(test)]
mod tests {
    use super::{DECODE_LIMIT_PX, still};

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    /// A GIF of `frames` frames, each a different colour.
    fn gif(frames: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            encoder
                .encode_frames((0..frames).map(|at| {
                    image::Frame::new(image::RgbaImage::from_pixel(
                        8,
                        8,
                        image::Rgba([at * 40, 0, 0, 255]),
                    ))
                }))
                .unwrap();
        }
        bytes
    }

    #[test]
    fn an_image_past_the_limit_is_not_decoded() {
        assert!(still(&png(DECODE_LIMIT_PX + 1, 1)).is_none());
    }

    #[test]
    fn an_emoji_decodes_within_the_largest_box_keeping_its_shape() {
        let wide = still(&png(400, 200)).unwrap();
        assert_eq!(wide.pixels.size(), (160, 80));
        assert!((wide.aspect - 2.0).abs() < 1e-3);
        let small = still(&png(32, 32)).unwrap();
        assert_eq!(small.pixels.size(), (32, 32), "a small one keeps its size");
        assert!(still(b"not an image").is_none());
    }

    #[test]
    fn a_gif_of_more_than_one_frame_is_animated_and_a_picture_of_one_is_not() {
        assert!(still(&gif(3)).unwrap().animated);
        assert!(!still(&gif(1)).unwrap().animated);
        assert!(!still(&png(8, 8)).unwrap().animated);
    }
}
