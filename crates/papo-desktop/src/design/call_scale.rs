//! The measures of a call at scale (`docs/design.md` §17.12, the "calls at scale" mock): each
//! surface's smallest tile, the tile height from which it tiles everyone in a grid, the column
//! beside a spotlight and the avatar row under the tiles. Starting values from the mock, to check
//! against the real panes (as §3's thresholds).

use rune::TextStyle;

use super::{AvatarSize, Font, Radius, WEIGHT_SEMIBOLD};

/// One surface's measures, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(
    clippy::struct_field_names,
    reason = "every measure is in points, and a number keeps its unit in its name"
)]
pub(crate) struct ScaleMeasures {
    /// No tile is shorter: fewer tiles, the rest in the avatar row.
    pub(crate) smallest_pt: f32,
    /// Automatic tiles cameras in a grid when they are at least this tall; `None` never (Show
    /// the call here: one picture and a column).
    pub(crate) grid_from_pt: Option<f32>,
    /// The column beside a spotlit picture.
    pub(crate) column_pt: f32,
    /// The row under a spotlit picture: at most this tall.
    pub(crate) below_row_max_pt: f32,
    /// The avatar row: its avatars, and the band they sit in.
    pub(crate) avatar_pt: f32,
    pub(crate) avatar_band_pt: f32,
}

/// Show the call here.
pub(crate) const SCALE_HERE: ScaleMeasures = ScaleMeasures {
    smallest_pt: 72.0,
    grid_from_pt: None,
    column_pt: 128.0,
    below_row_max_pt: 150.0,
    avatar_pt: 24.0,
    avatar_band_pt: 32.0,
};

/// The call channel's stage, compact (twice as wide as tall or more).
pub(crate) const SCALE_STAGE: ScaleMeasures = ScaleMeasures {
    smallest_pt: 72.0,
    grid_from_pt: Some(110.0),
    column_pt: 128.0,
    below_row_max_pt: 150.0,
    avatar_pt: 24.0,
    avatar_band_pt: 32.0,
};

/// The call channel's stage, tall (dragged taller, Hide chat).
pub(crate) const SCALE_TALL: ScaleMeasures = ScaleMeasures {
    smallest_pt: 96.0,
    grid_from_pt: Some(120.0),
    column_pt: 176.0,
    below_row_max_pt: 150.0,
    avatar_pt: 32.0,
    avatar_band_pt: 40.0,
};

/// The call viewer (full screen).
pub(crate) const SCALE_VIEWER: ScaleMeasures = ScaleMeasures {
    smallest_pt: 120.0,
    grid_from_pt: Some(150.0),
    column_pt: 240.0,
    below_row_max_pt: 200.0,
    avatar_pt: 40.0,
    avatar_band_pt: 48.0,
};

/// The row under a spotlit picture is this share of the room tall (§17.12: a fifth).
pub(crate) const BELOW_ROW_SHARE: f32 = 0.2;
/// Between the avatars of the avatar row.
pub(crate) const AVATAR_ROW_GAP_PT: f32 = 6.0;
/// The shape tiles in a column or row are planned at (§17.12: 16 : 9).
pub(crate) const PLANNED_ASPECT: f32 = 16.0 / 9.0;

/// An avatar of the avatar row, `side_pt` square, its badges (mic off at the bottom right, a
/// camera waiting for a tile at the top right) sized as the mock's.
pub(crate) fn row_avatar(side_pt: f32) -> AvatarSize {
    let badge_pt = (side_pt * ROW_BADGE_SHARE).round().max(ROW_BADGE_MIN_PT);
    AvatarSize {
        side_pt,
        radius: Radius((side_pt * ROW_RADIUS_SHARE).round()),
        ring_pt: badge_pt,
        mark_pt: (badge_pt * ROW_MARK_SHARE).round(),
        overhang_pt: ROW_BADGE_OVERHANG_PT,
        letter: Font(TextStyle::new(
            (side_pt * ROW_LETTER_SHARE).round(),
            WEIGHT_SEMIBOLD,
        )),
    }
}

/// The row avatar's corner, letter, badge and badge mark, as shares (the mock's).
const ROW_RADIUS_SHARE: f32 = 0.3;
const ROW_LETTER_SHARE: f32 = 0.42;
const ROW_BADGE_SHARE: f32 = 0.42;
const ROW_BADGE_MIN_PT: f32 = 12.0;
const ROW_MARK_SHARE: f32 = 0.7;
/// How far a badge reaches past the avatar's edges.
const ROW_BADGE_OVERHANG_PT: f32 = 4.0;

/// A tile at least this tall wears the 24 pt name chip (§17.12)…
pub(crate) const FULL_CHIP_FROM_PT: f32 = 140.0;
/// …at least this tall the 20 pt one; shorter, no chip at rest.
pub(crate) const COMPACT_CHIP_FROM_PT: f32 = 80.0;
/// The 20 pt chip: height, side padding, corner.
pub(crate) const COMPACT_CHIP_PT: f32 = 20.0;
pub(crate) const COMPACT_CHIP_PAD_PT: f32 = 6.0;
pub(crate) const COMPACT_CHIP_RADIUS: Radius = Radius(6.0);
/// A short tile's mic-off badge at its bottom right, in from its corner.
pub(crate) const CALL_BADGE_PT: f32 = 18.0;
pub(crate) const CALL_BADGE_INSET_PT: f32 = 5.0;

/// The room of avatars a voice call's stage grows into (§17.12, the tall stage's): cells of
/// 104 pt, each a 64 pt avatar with the name under it.
pub(crate) const VOICE_ROOM_CELL_PT: f32 = 104.0;
pub(crate) const VOICE_ROOM_AVATAR_PT: f32 = 64.0;
/// Between a room avatar's top and its cell's, and between it and its name.
pub(crate) const VOICE_ROOM_INSET_PT: f32 = 6.0;
pub(crate) const VOICE_ROOM_NAME_GAP_PT: f32 = 8.0;

/// Picture in picture's talker inset (§17.12): 48 pt tall, 8 pt in from the picture's corner.
pub(crate) const PIP_TALKER_PT: f32 = 48.0;
pub(crate) const PIP_TALKER_INSET_PT: f32 = 8.0;
