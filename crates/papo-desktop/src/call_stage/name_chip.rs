//! A tile's chips (`docs/design.md` §17.2, §17.12): the name chip at the bottom left, sized by
//! the tile's height so nothing covers a face (24 pt from 140 pt up, 20 pt from 80 pt, none at
//! rest below that, where an 18 pt mic-off badge shows while the mic is off and the chip comes
//! on hover or focus); a share's chip is always the 24 pt one. And a chip in a tile's centre
//! (your camera's state, a weak connection).
//!
//! Owns the chips' look; what they say is `tiles`'.

use rune::{Color, El, Icon, el, icon, row, text};

use crate::design::{
    CALL_BADGE_INSET_PT, CALL_BADGE_PT, COMPACT_CHIP_FROM_PT, COMPACT_CHIP_PAD_PT, COMPACT_CHIP_PT,
    COMPACT_CHIP_RADIUS, FULL_CHIP_FROM_PT, Look, TILE_CHIP_GAP_PT, TILE_CHIP_INSET_PT,
    TILE_CHIP_MARK_PT, TILE_CHIP_PAD_PT, TILE_CHIP_PT, TILE_CHIP_RADIUS, TYPE_CAPTION_MEDIUM,
    TYPE_SMALL_MEDIUM, TileInk,
};
use crate::icons::MIC_OFF;
use crate::message_media::video_bar::{glass, tint};

/// Which name chip a tile wears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChipSize {
    /// 24 pt, on glass.
    Full,
    /// 20 pt, on glass.
    Compact,
    /// None at rest: 20 pt, tinted to fade in on hover or focus.
    OnHover,
}

impl ChipSize {
    /// The chip of a tile `height_pt` tall; a share's is always the full one.
    pub(super) fn of(height_pt: f32, screen: bool) -> ChipSize {
        if screen || height_pt >= FULL_CHIP_FROM_PT {
            ChipSize::Full
        } else if height_pt >= COMPACT_CHIP_FROM_PT {
            ChipSize::Compact
        } else {
            ChipSize::OnHover
        }
    }
}

/// The name chip at the tile's bottom left: `mark` in its colour, then `words`.
pub(super) fn name_chip(
    size: ChipSize,
    mark: Option<(&'static Icon, Color)>,
    words: &str,
    ink: &TileInk,
    look: &Look,
) -> El {
    let chip = match size {
        ChipSize::Full => glass(chip(mark, words, ink.chip_ink, false, look)),
        ChipSize::Compact => glass(chip(mark, words, ink.chip_ink, true, look)),
        // Glass would show solid while fading: a tint fades with the tile's hover group.
        ChipSize::OnHover => {
            tint(chip(mark, words, ink.chip_ink, true, look)).group_opacity(0.0, 1.0)
        }
    };
    el().pin(
        Some(TILE_CHIP_INSET_PT),
        None,
        None,
        Some(TILE_CHIP_INSET_PT),
    )
    .child(chip.a11y_hidden())
}

/// A short tile's mic-off badge at its bottom right, shown at rest.
pub(super) fn mic_off_badge(ink: &TileInk) -> El {
    tint(
        el().pin(
            None,
            None,
            Some(CALL_BADGE_INSET_PT),
            Some(CALL_BADGE_INSET_PT),
        )
        .size(CALL_BADGE_PT, CALL_BADGE_PT)
        .radius(CALL_BADGE_PT / 2.0)
        .center()
        .a11y_hidden()
        .child(icon(&MIC_OFF, TILE_CHIP_MARK_PT).color(ink.chip_off)),
    )
}

/// A 24 pt chip on glass for a tile's centre: `mark` in its colour, then `words` in `colour`.
pub(super) fn centre_chip(
    mark: Option<(&'static Icon, Color)>,
    words: &str,
    colour: Color,
    look: &Look,
) -> El {
    glass(chip(mark, words, colour, false, look))
}

/// A chip's row: 24 pt, or 20 pt with 11 pt words when `compact`.
fn chip(
    mark: Option<(&'static Icon, Color)>,
    words: &str,
    colour: Color,
    compact: bool,
    look: &Look,
) -> El {
    let (height_pt, pad_pt, radius, font) = if compact {
        (
            COMPACT_CHIP_PT,
            COMPACT_CHIP_PAD_PT,
            COMPACT_CHIP_RADIUS,
            TYPE_CAPTION_MEDIUM,
        )
    } else {
        (
            TILE_CHIP_PT,
            TILE_CHIP_PAD_PT,
            TILE_CHIP_RADIUS,
            TYPE_SMALL_MEDIUM,
        )
    };
    row()
        .h(height_pt)
        .px(pad_pt)
        .gap(TILE_CHIP_GAP_PT)
        .center_y()
        .radius(look.radius(radius))
        .children(mark.map(|(mark, mark_colour)| {
            icon(mark, TILE_CHIP_MARK_PT)
                .color(mark_colour)
                .a11y_hidden()
        }))
        .child(
            text(words.to_owned())
                .font(look.font(font))
                .color(colour)
                .max_lines(1),
        )
}

#[cfg(test)]
mod tests {
    use super::ChipSize;

    #[test]
    fn a_tile_wears_a_smaller_chip_as_it_gets_shorter_and_none_at_rest_under_80_pt() {
        assert_eq!(ChipSize::of(140.0, false), ChipSize::Full);
        assert_eq!(ChipSize::of(139.0, false), ChipSize::Compact);
        assert_eq!(ChipSize::of(80.0, false), ChipSize::Compact);
        assert_eq!(ChipSize::of(79.0, false), ChipSize::OnHover);
        assert_eq!(
            ChipSize::of(60.0, true),
            ChipSize::Full,
            "a share's is always full"
        );
    }
}
