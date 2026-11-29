//! How many pixels a picture needs to draw sharp in its box, and whether a decoded one has them
//! (`docs/design.md` §14.4): a cropped picture (`MediaFit::Fill`) must cover both sides of its
//! box, a letterboxed one only the side it meets. The client decodes pictures to the size this
//! asks for and keeps the server's thumbnail when it is enough; decoding is the client's.

use super::{MediaFit, MediaSize};

/// The long side, in device pixels, a picture of shape `aspect` (width over height; unknown when
/// none) must have to draw sharp in a `width_pt` × `height_pt` box at `scale` device pixels per
/// point with `fit`. Without a shape it is the box's long side.
#[must_use]
pub fn needed_long_px(
    width_pt: f32,
    height_pt: f32,
    fit: MediaFit,
    aspect: Option<f32>,
    scale: f32,
) -> f32 {
    let box_width = (width_pt * scale).max(1.0);
    let box_height = (height_pt * scale).max(1.0);
    let Some(aspect) = aspect.filter(|aspect| aspect.is_finite() && *aspect > 0.0) else {
        return box_width.max(box_height);
    };
    // The picture's sides when its long side is one.
    let (picture_width, picture_height) = if aspect >= 1.0 {
        (1.0, 1.0 / aspect)
    } else {
        (aspect, 1.0)
    };
    let across = box_width / picture_width;
    let down = box_height / picture_height;
    match fit {
        MediaFit::Fill => across.max(down),
        MediaFit::Letterbox => across.min(down),
    }
}

/// The shape a [`MediaSize`] states, width over height; none when it is unknown.
#[must_use]
pub fn aspect_of(size: MediaSize) -> Option<f32> {
    match size {
        MediaSize::Exact {
            width_px,
            height_px,
        }
        | MediaSize::Shape {
            width_px,
            height_px,
        } => {
            #[expect(
                clippy::cast_precision_loss,
                reason = "picture sides are far below 2^24"
            )]
            let aspect = width_px as f32 / height_px as f32;
            Some(aspect)
        }
        MediaSize::Unknown => None,
    }
}

/// Whether a picture decoded to `decoded` pixels (width, height) draws sharp in a
/// `width_pt` × `height_pt` box at `scale` with `fit`: cropped, it covers both of the box's
/// sides; letterboxed, it meets one. A pixel short is still sharp: a decode to a requested size
/// rounds.
#[must_use]
pub fn sharp_enough(
    decoded: (u32, u32),
    width_pt: f32,
    height_pt: f32,
    fit: MediaFit,
    scale: f32,
) -> bool {
    let (width, height) = decoded;
    if width == 0 || height == 0 {
        return false;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "picture sides are far below 2^24"
    )]
    let (width, height) = (width as f32 + 1.0, height as f32 + 1.0);
    let covers_width = width >= width_pt * scale;
    let covers_height = height >= height_pt * scale;
    match fit {
        MediaFit::Fill => covers_width && covers_height,
        MediaFit::Letterbox => covers_width || covers_height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cropped_wide_picture_needs_more_than_its_box_long_side() {
        // A 4:1 picture cropped to fill a 200 × 150 pt cell at 2×: its height must cover 300 px,
        // so its long side must be 1200 px, not the cell's 400.
        assert!(
            (needed_long_px(200.0, 150.0, MediaFit::Fill, Some(4.0), 2.0) - 1200.0).abs() < 0.01
        );
        // Letterboxed, it only has to meet the width.
        assert!(
            (needed_long_px(200.0, 150.0, MediaFit::Letterbox, Some(4.0), 2.0) - 400.0).abs()
                < 0.01
        );
        // A tall picture in a wide cell, cropped: its width must cover the cell.
        assert!(
            (needed_long_px(300.0, 100.0, MediaFit::Fill, Some(0.5), 1.0) - 600.0).abs() < 0.01
        );
    }

    #[test]
    fn without_a_shape_the_box_long_side_is_needed() {
        assert!(
            (needed_long_px(448.0, 252.0, MediaFit::Letterbox, None, 1.5) - 672.0).abs() < 0.01
        );
    }

    #[test]
    fn a_thumbnail_is_enough_only_when_it_covers_what_the_box_draws() {
        // A 1024 × 768 thumbnail in a 448 × 336 pt box at 2× (896 × 672 px): enough.
        assert!(sharp_enough((1024, 768), 448.0, 336.0, MediaFit::Fill, 2.0));
        // The same box at 3× needs 1344 px: not enough.
        assert!(!sharp_enough(
            (1024, 768),
            448.0,
            336.0,
            MediaFit::Fill,
            3.0
        ));
        // A panorama thumbnail cropped into a square cell is short on its height.
        assert!(!sharp_enough(
            (1024, 256),
            199.0,
            199.0,
            MediaFit::Fill,
            2.0
        ));
        // Letterboxed in the same cell its width is what counts.
        assert!(sharp_enough(
            (1024, 256),
            199.0,
            199.0,
            MediaFit::Letterbox,
            2.0
        ));
        // A decode a pixel short of its request still counts as sharp.
        assert!(sharp_enough((895, 671), 448.0, 336.0, MediaFit::Fill, 2.0));
        assert!(!sharp_enough((0, 10), 10.0, 10.0, MediaFit::Fill, 1.0));
    }

    #[test]
    fn a_stated_size_gives_its_shape() {
        let exact = MediaSize::exact(1600, 1200);
        assert!(aspect_of(exact).is_some_and(|aspect| (aspect - 4.0 / 3.0).abs() < 1e-6));
        assert_eq!(aspect_of(MediaSize::Unknown), None);
    }
}
