//! The measures of the image editor (`docs/design.md` §14.10): its stage,
//! the frame over it and the preview that stands for the stage when a file
//! can't be cropped. The dialog's own measures are the popups'.

use rune::Color;

/// The stage's fill, near black in every theme (it is about the picture):
/// `#0B0C0E`, in Rune's linear light.
pub(crate) const EDITOR_STAGE: Color = Color {
    r: 0.003_346_536,
    g: 0.003_676_507,
    b: 0.004_391_442,
    a: 1.0,
};
/// The frame's white edge, in points.
pub(crate) const EDITOR_FRAME_EDGE_PT: f32 = 2.0;
/// How dark the stage is outside the frame.
pub(crate) const EDITOR_OUTSIDE_ALPHA: f32 = 0.55;
/// The rule-of-thirds lines while the picture moves.
pub(crate) const EDITOR_THIRDS_ALPHA: f32 = 0.35;
/// A Free frame's corner handle, in points.
pub(crate) const EDITOR_HANDLE_PT: f32 = 14.0;
/// A GIF's or video's preview, where an image has its stage, in points.
pub(crate) const EDITOR_PREVIEW_HEIGHT_PT: f32 = 240.0;
/// A tile's marks (anonymized, random name), and their icons, in points:
/// smaller than ✕, so two sit clear of it on a 72 pt tile.
pub(crate) const TILE_MARK_PT: (f32, f32) = (18.0, 11.0);
/// A recording's stage in the editor, in points: half the image stage, near
/// black like it.
pub(crate) const TIMELINE_STAGE_HEIGHT_PT: f32 = 168.0;
/// The timeline's inset from the stage's sides and top, and its height, in
/// points.
pub(crate) const TIMELINE_INSET_PT: (f32, f32) = (28.0, 46.0);
pub(crate) const TIMELINE_HEIGHT_PT: f32 = 76.0;
/// A waveform bar and the gap after it, in points (the player's bars).
pub(crate) const TIMELINE_BAR_PT: (f32, f32) = (2.0, 2.0);
/// How light a waveform bar is.
pub(crate) const TIMELINE_BAR_ALPHA: f32 = 0.85;
/// A trim handle: its width, height and corner, in points.
pub(crate) const TIMELINE_HANDLE_PT: (f32, f32, f32) = (14.0, 44.0, 5.0);
/// The grip line inside a handle, in points.
pub(crate) const TIMELINE_GRIP_PT: (f32, f32) = (2.0, 16.0);
/// The playhead's width and how far it reaches past the timeline, in points.
pub(crate) const TIMELINE_PLAYHEAD_PT: (f32, f32) = (2.0, 10.0);
/// The playhead's time label's backing.
pub(crate) const TIMELINE_LABEL_ALPHA: f32 = 0.6;
/// The play button's side, and a Start or End field's width, in points.
pub(crate) const TIMELINE_PLAY_PT: f32 = 32.0;
pub(crate) const TIMELINE_FIELD_PT: (f32, f32) = (74.0, 28.0);
/// A video's preview over its timeline in the editor, in points (`Papo-D7d-mock.html`).
pub(crate) const VIDEO_PREVIEW_HEIGHT_PT: f32 = 212.0;
/// How many thumbnails a video's timeline shows.
pub(crate) const VIDEO_THUMBNAILS: usize = 10;
/// A keyframe's tick above a video's timeline: its width and height, in points, and its gap
/// above the strip.
pub(crate) const TIMELINE_TICK_PT: (f32, f32) = (1.5, 6.0);
pub(crate) const TIMELINE_TICK_GAP_PT: f32 = 3.0;
/// Keyframes beyond this many draw no ticks: they would be a smear.
pub(crate) const TIMELINE_MAX_TICKS: usize = 120;
/// The dashed outline of the part a lossless cut really sends: its width, dash and gap, in
/// points.
pub(crate) const TIMELINE_SENT_EDGE_PT: (f32, f32, f32) = (1.5, 4.0, 3.0);
