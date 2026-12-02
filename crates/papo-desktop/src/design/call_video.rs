//! The measures and colours of a call's video on the stage (`docs/design.md` §17.2): how tall the
//! video stage is, its grid of 16 : 9 tiles, a tile's avatar, talking ring and name chip, and the
//! controls' own row under the tiles. Where tiles go, and their shapes, are `call_layout`'s.
//!
//! A tile without a picture sits on the stage's glass in the theme's tokens ([`TileInk`]); a
//! picture keeps its own dark letterbox, and what sits on a picture (the name chip, a tile's
//! state) is dark glass in every theme, as on a message's video (`design/video.rs`).

use rune::{Color, TextStyle};

use super::{AvatarSize, Look, Radius, WEIGHT_SEMIBOLD};

/// The video stage takes this share of the conversation's height…
pub(crate) const VIDEO_STAGE_SHARE: f32 = 0.45;
/// …at least this tall…
pub(crate) const VIDEO_STAGE_MIN_PT: f32 = 240.0;
/// …and at most this share of it.
pub(crate) const VIDEO_STAGE_MAX_SHARE: f32 = 0.70;
/// The controls' own row under the tiles, never over a face.
pub(crate) const VIDEO_CONTROLS_ROW_PT: f32 = 64.0;
/// The call's stage brought into another conversation, with video (§17.4).
pub(crate) const HERE_VIDEO_PT: f32 = 360.0;
/// The tiles' padding inside the stage, above and at the sides.
pub(crate) const VIDEO_STAGE_PAD_PT: f32 = 12.0;
/// Between tiles.
pub(crate) const TILE_GAP_PT: f32 = 8.0;
/// A tile's corner radius (`radius.card`).
pub(crate) const TILE_RADIUS: Radius = Radius(10.0);
/// The avatar of a tile without a picture: this share of the tile's height.
const TILE_AVATAR_SHARE: f32 = 0.38;
/// The avatar's corner radius and letter, as shares of its side (the mock's).
const TILE_AVATAR_RADIUS_SHARE: f32 = 0.31;
const TILE_AVATAR_LETTER_SHARE: f32 = 0.42;
/// The talking ring, inside the tile's edge.
pub(crate) const TILE_RING_PT: f32 = 2.0;
/// The name chip and a tile's state chip: height, inset from the tile's corner, side padding.
pub(crate) const TILE_CHIP_PT: f32 = 24.0;
pub(crate) const TILE_CHIP_INSET_PT: f32 = 8.0;
pub(crate) const TILE_CHIP_PAD_PT: f32 = 8.0;
/// The chip's corner radius.
pub(crate) const TILE_CHIP_RADIUS: Radius = Radius(7.0);
/// The pointer's buttons at a tile's top right (§17.2): 28 pt dark glass, 16 pt icons, 4 pt
/// apart, as far in as the chips.
pub(crate) const TILE_BUTTON_PT: f32 = 28.0;
pub(crate) const TILE_BUTTON_ICON_PT: f32 = 16.0;
pub(crate) const TILE_BUTTON_GAP_PT: f32 = 4.0;
/// The column the others go to while a tile is spotlit.
pub(crate) const SPOTLIGHT_COLUMN_PT: f32 = 128.0;
/// The least a tile is tall before the stage grows by itself for it (Christian, 2026-12-02):
/// in the grid, and in the column or row beside a spotlight.
pub(crate) const MIN_GRID_TILE_PT: f32 = 96.0;
pub(crate) const MIN_SIDE_TILE_PT: f32 = 72.0;
/// The least the spotlit picture is tall before the stage grows for it.
pub(crate) const MIN_SPOTLIT_PT: f32 = 240.0;
/// The row under a spotlit picture (people below): its share of the room's height, and its
/// largest height.
pub(crate) const SPOTLIGHT_ROW_SHARE: f32 = 0.25;
pub(crate) const SPOTLIGHT_ROW_MAX_PT: f32 = 160.0;
/// A stuck picture's opacity: the last frame dims (§17.2).
pub(crate) const STUCK_PICTURE_OPACITY: f32 = 0.45;
/// A mark leading the name on the chip (microphone off).
pub(crate) const TILE_CHIP_MARK_PT: f32 = 12.0;
/// Between a chip's mark and its words.
pub(crate) const TILE_CHIP_GAP_PT: f32 = 4.0;

/// The video stage's height in a conversation `conversation_pt` tall: 45 % of it, at least
/// 240 pt, and at most 70 %, which wins in a conversation too short for both, so the chat keeps
/// its share. Before the conversation is first measured: 240 pt.
pub(crate) fn video_stage_height(conversation_pt: f32) -> f32 {
    video_stage_height_at(conversation_pt, VIDEO_STAGE_SHARE)
}

/// The video stage's height at `share` of a conversation `conversation_pt` tall (dragged, §17.2):
/// held between its least height and its largest share, as the default is.
pub(crate) fn video_stage_height_at(conversation_pt: f32, share: f32) -> f32 {
    if conversation_pt <= 0.0 {
        return VIDEO_STAGE_MIN_PT;
    }
    (conversation_pt * share)
        .max(VIDEO_STAGE_MIN_PT)
        .min(conversation_pt * VIDEO_STAGE_MAX_SHARE)
        .round()
}

#[cfg(test)]
mod tests {
    use super::video_stage_height;

    #[test]
    fn the_video_stage_is_45_percent_between_240_pt_and_70_percent() {
        assert_eq!(video_stage_height(1000.0), 450.0);
        assert_eq!(video_stage_height(400.0), 240.0);
        // Too short for 240: the chat keeps 30 %.
        assert_eq!(video_stage_height(300.0), 210.0);
        assert_eq!(video_stage_height(0.0), 240.0);
    }
}

/// The avatar of a tile `tile_height_pt` tall: 38 % of it, rounded and lettered as the mock's.
pub(crate) fn tile_avatar(tile_height_pt: f32) -> AvatarSize {
    let side_pt = (tile_height_pt * TILE_AVATAR_SHARE).round();
    AvatarSize {
        side_pt,
        radius: Radius((side_pt * TILE_AVATAR_RADIUS_SHARE).round()),
        ring_pt: 0.0,
        mark_pt: 0.0,
        overhang_pt: 0.0,
        letter: super::Font(TextStyle::new(
            (side_pt * TILE_AVATAR_LETTER_SHARE).round(),
            WEIGHT_SEMIBOLD,
        )),
    }
}

/// The tiles' colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TileInk {
    /// A tile without a picture: on the stage's glass, as its controls are.
    pub(crate) surface: Color,
    /// Behind a picture that doesn't fill its tile: its own dark letterbox.
    pub(crate) letterbox: Color,
    /// A chip's words, on dark glass in every theme.
    pub(crate) chip_ink: Color,
    /// A chip's mark that says something is off (microphone off): `danger` washed for dark.
    pub(crate) chip_off: Color,
    /// A chip that warns (a stuck picture's "Weak connection"): `warning`, lifted for dark glass.
    pub(crate) chip_warning: Color,
    /// The talking ring.
    pub(crate) ring: Color,
}

impl TileInk {
    /// The tiles' colours in `look`'s theme.
    pub(crate) fn of(look: &Look) -> TileInk {
        let palette = &look.palette;
        TileInk {
            surface: look.on_pill(palette.surface_pill_hover),
            letterbox: Color::BLACK,
            chip_ink: Color::WHITE,
            chip_off: rune::oklch(0.74, 0.14, 25.0),
            chip_warning: rune::oklch(0.84, 0.14, 85.0),
            ring: palette.call_speaking,
        }
    }
}
