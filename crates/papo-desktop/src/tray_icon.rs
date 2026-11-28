//! The tray icon's pixels (`docs/design.md` §8, D9 additions): Papo's icon,
//! and with Tray counter on the rail's badge on its corner: a mention-red
//! pill with the count ("3", "3+", "99+") for mentions and direct messages,
//! else a dot while something is unread.
//!
//! The tray takes pixels only (`StatusNotifierItem` has no overlay), so the
//! badge is drawn here: the count outlined from the bundled Inter SemiBold
//! (`skrifa`), the pill and the outlines as an SVG rasterised by Rune, then
//! laid over the icon. Pure: what the badge says is `badges`'.

use std::fmt::Write as _;

use rune::Color;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

use crate::badges::Badge;

/// The icon's side, in pixels.
pub(crate) const ICON_PX: u32 = 64;
/// The pill's height, and a one- or two-character pill's width.
const PILL_PX: f32 = 34.0;
/// The count's size: its em, in pixels.
const COUNT_EM_PX: f32 = 24.0;
/// Room left and right of a longer count.
const PILL_PAD_PX: f32 = 5.0;
/// The unread dot's side.
const DOT_PX: f32 = 22.0;

/// What the tray's badge shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    /// Nothing unread, or the counter is off.
    Nothing,
    /// Something unread, nothing counted.
    Dot,
    /// Mentions and direct messages, as the badge writes them.
    Count(String),
}

impl Mark {
    /// The mark of `badge`.
    pub(crate) fn of(badge: Badge) -> Mark {
        match badge.mentions() {
            Some(count) => Mark::Count(count.shown()),
            None if badge.is_unread() => Mark::Dot,
            None => Mark::Nothing,
        }
    }
}

/// `icon` (straight RGBA, [`ICON_PX`] square) with `mark` in `fill` on its
/// bottom-right corner and the count in `on_fill`; the icon as it is when
/// the mark is nothing or can't be drawn.
pub(crate) fn badged(icon: &[u8], mark: &Mark, fill: Color, on_fill: Color) -> Vec<u8> {
    let mut pixels = icon.to_vec();
    let Some(svg) = badge_svg(mark, fill, on_fill) else {
        return pixels;
    };
    match rune::image::svg_rgba_cover(svg.as_bytes(), ICON_PX) {
        Ok(badge) => over(&mut pixels, &badge),
        Err(error) => log::warn!("the tray badge was not drawn: {error}"),
    }
    pixels
}

/// The badge alone as an SVG of the icon's size; none for no mark.
fn badge_svg(mark: &Mark, fill: Color, on_fill: Color) -> Option<String> {
    let side = f32_px(ICON_PX);
    let shape = match mark {
        Mark::Nothing => return None,
        Mark::Dot => {
            let radius = DOT_PX / 2.0;
            format!(
                r#"<circle cx="{cx}" cy="{cy}" r="{radius}" fill="{fill}"/>"#,
                cx = side - radius,
                cy = side - radius,
                fill = fill.hex(),
            )
        }
        Mark::Count(count) => {
            let (path, width) = outline(count)?;
            let pill_width = (width + 2.0 * PILL_PAD_PX).max(PILL_PX);
            let left = side - pill_width;
            let top = side - PILL_PX;
            // The digits' cap height centres in the pill.
            let baseline = top + PILL_PX / 2.0 + CAP_HEIGHT_EM * COUNT_EM_PX / 2.0;
            let text_left = left + (pill_width - width) / 2.0;
            format!(
                r#"<rect x="{left}" y="{top}" width="{pill_width}" height="{PILL_PX}" rx="{radius}" fill="{fill}"/><path transform="translate({text_left} {baseline})" d="{path}" fill="{on}"/>"#,
                radius = PILL_PX / 2.0,
                fill = fill.hex(),
                on = on_fill.hex(),
            )
        }
    };
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 {side} {side}">{shape}</svg>"#
    ))
}

/// Inter's cap height, as a share of its em: digits stand on the baseline
/// and reach it.
const CAP_HEIGHT_EM: f32 = 0.727;

/// `text` outlined in Inter SemiBold at [`COUNT_EM_PX`], as SVG path data
/// from its baseline's left end, and its advance; none when the font lacks
/// one of its characters.
fn outline(text: &str) -> Option<(String, f32)> {
    let font = FontRef::new(crate::fonts::INTER_SEMIBOLD).ok()?;
    let size = Size::new(COUNT_EM_PX);
    let metrics = font.glyph_metrics(size, LocationRef::default());
    let glyphs = font.outline_glyphs();
    let mut pen = SvgPen::default();
    for character in text.chars() {
        let glyph = font.charmap().map(character)?;
        glyphs
            .get(glyph)?
            .draw(
                DrawSettings::unhinted(size, LocationRef::default()),
                &mut pen,
            )
            .ok()?;
        pen.x += metrics.advance_width(glyph)?;
    }
    Some((pen.path, pen.x))
}

/// Writes outlines as SVG path data, each glyph `x` along, y pointing down.
#[derive(Default)]
struct SvgPen {
    path: String,
    x: f32,
}

impl OutlinePen for SvgPen {
    fn move_to(&mut self, x: f32, y: f32) {
        let _ = write!(self.path, "M{} {}", self.x + x, -y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let _ = write!(self.path, "L{} {}", self.x + x, -y);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let _ = write!(
            self.path,
            "Q{} {} {} {}",
            self.x + cx0,
            -cy0,
            self.x + x,
            -y
        );
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let _ = write!(
            self.path,
            "C{} {} {} {} {} {}",
            self.x + cx0,
            -cy0,
            self.x + cx1,
            -cy1,
            self.x + x,
            -y
        );
    }

    fn close(&mut self) {
        self.path.push('Z');
    }
}

/// Lays `top` over `bottom`, both straight RGBA of one size.
fn over(bottom: &mut [u8], top: &[u8]) {
    let (bottom, _) = bottom.as_chunks_mut::<4>();
    let (top, _) = top.as_chunks::<4>();
    for (under, above) in bottom.iter_mut().zip(top) {
        let alpha = f32::from(above[3]) / 255.0;
        if alpha == 0.0 {
            continue;
        }
        let under_alpha = f32::from(under[3]) / 255.0;
        let out_alpha = alpha + under_alpha * (1.0 - alpha);
        for channel in 0..3 {
            let mixed = (f32::from(above[channel]) * alpha
                + f32::from(under[channel]) * under_alpha * (1.0 - alpha))
                / out_alpha;
            under[channel] = channel_u8(mixed);
        }
        under[3] = channel_u8(out_alpha * 255.0);
    }
}

/// A channel value rounded into 0–255.
fn channel_u8(value: f32) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0–255 first"
    )]
    let byte = value.round().clamp(0.0, 255.0) as u8;
    byte
}

/// A pixel count as SVG takes it.
fn f32_px(px: u32) -> f32 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "an icon is far smaller than 2^24 px"
    )]
    let side = px as f32;
    side
}

#[cfg(test)]
mod tests {
    //! The badge on a plain icon.

    use super::*;

    fn plain() -> Vec<u8> {
        [10, 20, 30, 255].repeat((ICON_PX * ICON_PX) as usize)
    }

    fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
        let at = ((y * ICON_PX + x) * 4) as usize;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    #[test]
    fn no_mark_leaves_the_icon_as_it_is() {
        let icon = plain();
        assert_eq!(
            badged(&icon, &Mark::Nothing, Color::WHITE, Color::BLACK),
            icon
        );
    }

    #[test]
    fn a_count_draws_a_pill_on_the_bottom_right_corner_and_the_top_left_stays() {
        let icon = plain();
        let red = rune::color::hex("#f4514f").unwrap();
        let drawn = badged(&icon, &Mark::Count("3".to_owned()), red, Color::WHITE);
        assert_eq!(pixel(&drawn, 2, 2), [10, 20, 30, 255]);
        // The pill's left edge, at its middle height, away from the digit.
        assert_eq!(pixel(&drawn, 34, 47), [0xf4, 0x51, 0x4f, 255]);
        // Some of the pill is the white digit.
        let white = (34..64)
            .flat_map(|x| (30..64).map(move |y| (x, y)))
            .any(|(x, y)| pixel(&drawn, x, y)[..3] == [255, 255, 255]);
        assert!(white, "the count is drawn");
    }

    #[test]
    fn a_dot_marks_unread_and_every_count_can_be_outlined() {
        let drawn = badged(&plain(), &Mark::Dot, Color::WHITE, Color::BLACK);
        assert_eq!(pixel(&drawn, 53, 53), [255, 255, 255, 255]);
        for count in ["0", "9", "42", "3+", "99+"] {
            assert!(outline(count).is_some(), "{count}");
        }
    }
}
