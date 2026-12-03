//! The pixel route's fixed encodings, from synthetic pictures.

//! Synthetic pictures only; no file from a camera is needed to prove the geometry.

use super::*;
use image::{Rgb, RgbImage, Rgba, RgbaImage};

fn gradient(width: u32, height: u32) -> DynamicImage {
    DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| {
        Rgb([
            u8::try_from(x % 256).unwrap(),
            u8::try_from(y % 256).unwrap(),
            7,
        ])
    }))
}

#[test]
fn a_quarter_turn_swaps_the_sides_clockwise() {
    let turned = edit(gradient(4, 2), 1, None).unwrap();
    assert_eq!((turned.width(), turned.height()), (2, 4));
    // The top-left pixel of the source ends up top-right after a clockwise turn.
    assert_eq!(turned.to_rgb8().get_pixel(1, 0).0, [0, 0, 7]);
}

#[test]
fn four_turns_are_the_identity() {
    let source = gradient(5, 3);
    assert_eq!(
        edit(source.clone(), 4, None).unwrap().to_rgb8(),
        source.to_rgb8()
    );
}

#[test]
fn a_crop_is_taken_after_the_turn() {
    let crop = CropRect {
        x: 0,
        y: 1,
        width: 2,
        height: 2,
    };
    let cropped = edit(gradient(4, 2), 1, Some(crop)).unwrap();
    assert_eq!((cropped.width(), cropped.height()), (2, 2));
}

#[test]
fn empty_and_out_of_bounds_crops_are_refused() {
    for rect in [
        CropRect {
            x: 0,
            y: 0,
            width: 0,
            height: 1,
        },
        CropRect {
            x: 3,
            y: 0,
            width: 2,
            height: 1,
        },
        CropRect {
            x: u32::MAX,
            y: 0,
            width: 2,
            height: 1,
        },
    ] {
        assert_eq!(
            edit(gradient(4, 2), 0, Some(rect)).map(|_| ()),
            Err(ImageError::InvalidEdit)
        );
    }
}

#[test]
fn a_fixed_upload_is_exactly_the_target_size_and_a_jpeg_when_opaque() {
    let picture = Picture {
        pixels: gradient(300, 200),
        icc_profile: None,
    };
    let (bytes, format) = encode_fixed_with(false, &picture, 64, 64, 2 * 1024 * 1024).unwrap();
    assert_eq!(format, ImageFormat::Jpeg);
    let decoded = image::load_from_memory(&bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (64, 64));
}

#[test]
fn transparency_keeps_a_fixed_upload_a_png() {
    let pixels = DynamicImage::ImageRgba8(RgbaImage::from_pixel(40, 40, Rgba([1, 2, 3, 0])));
    let (bytes, format) = encode_fixed_with(
        false,
        &Picture {
            pixels,
            icc_profile: None,
        },
        32,
        32,
        usize::MAX,
    )
    .unwrap();
    assert_eq!(format, ImageFormat::Png);
    assert!(image::load_from_memory(&bytes).unwrap().color().has_alpha());
}

#[test]
fn a_fixed_upload_that_cannot_fit_its_cap_is_a_typed_error() {
    let picture = Picture {
        pixels: gradient(300, 200),
        icc_profile: None,
    };
    assert_eq!(
        encode_fixed_with(false, &picture, 64, 64, 10).map(|_| ()),
        Err(ImageError::TooLarge)
    );
}

#[test]
fn a_still_gif_edit_is_written_as_a_png() {
    let picture = Picture {
        pixels: gradient(8, 8),
        icc_profile: None,
    };
    let mut out = Vec::new();
    assert_eq!(
        encode_like(&picture, ImageFormat::Gif, &mut out),
        Ok(ImageFormat::Png)
    );
    assert!(out.starts_with(b"\x89PNG"));
}

#[test]
fn the_colour_profile_survives_a_re_encode() {
    // An sRGB-like profile is not parsed by the encoder; the bytes only need to round-trip.
    let profile = vec![7_u8; 128];
    let picture = Picture {
        pixels: gradient(8, 8),
        icc_profile: Some(profile.clone()),
    };
    let mut out = Vec::new();
    encode_like(&picture, ImageFormat::Png, &mut out).unwrap();
    let mut decoder = ImageReader::with_format(std::io::Cursor::new(out), image::ImageFormat::Png)
        .into_decoder()
        .unwrap();
    assert_eq!(decoder.icc_profile().unwrap(), Some(profile));
}
