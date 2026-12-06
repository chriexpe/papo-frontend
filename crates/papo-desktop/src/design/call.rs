//! The measures and colours of calls (`docs/design.md` §17): the stage at the top of a call
//! channel's conversation, its controls and its strip of avatars, the people under a call
//! channel in the list, and the disc on the rail tile of the server you are in a call on.
//!
//! The stage is a glass panel in the theme's tokens, as the header pills are ([`StageInk`]);
//! `call.speaking` is the palette's (`Palette::call_speaking`), as it sits on every theme's
//! sidebar too. The call pill and its card (§17.3) are glass too, with the header pills.

use rune::{Color, oklch};

use super::{AvatarSize, Look, Radius, TYPE_CAPTION_MEDIUM, TYPE_TITLE};

/// The stage's distance from the conversation's sides.
pub(crate) const STAGE_INSET_PT: f32 = 8.0;
/// The stage when nobody is in the call: one line of text and the join controls.
pub(crate) const STAGE_EMPTY_HEIGHT_PT: f32 = 64.0;
/// The stage as a strip of avatars: people not joined, or a voice-only call.
pub(crate) const STAGE_STRIP_HEIGHT_PT: f32 = 112.0;
/// The strip's padding at its sides.
pub(crate) const STAGE_PAD_PT: f32 = 16.0;
/// Between the strip's avatars.
pub(crate) const STRIP_GAP_PT: f32 = 14.0;
/// The column each strip avatar and its name take.
pub(crate) const STRIP_COLUMN_PT: f32 = 64.0;
/// Between a strip avatar and its name.
pub(crate) const STRIP_NAME_GAP_PT: f32 = 6.0;
/// A strip avatar (48 pt, `radius` 15) and its one badge (mic off, else sound off).
pub(crate) const AVATAR_STRIP: AvatarSize = AvatarSize {
    side_pt: 48.0,
    radius: Radius(15.0),
    ring_pt: 20.0,
    mark_pt: 12.0,
    overhang_pt: 3.0,
    letter: TYPE_TITLE,
};
/// The talking ring: its width, and its gap from the avatar (2 pt on the stage).
pub(crate) const STRIP_RING_PT: f32 = 2.0;
/// How far the ring reaches past the avatar: the strip keeps that much room inside its clip.
pub(crate) const STRIP_RING_REACH_PT: f32 = 2.0 * STRIP_RING_PT;
/// The tile of the empty stage's speaker mark.
pub(crate) const STAGE_MARK_TILE_PT: f32 = 32.0;
/// Its corner radius.
pub(crate) const STAGE_MARK_RADIUS: Radius = Radius(10.0);
/// A stage control: a 40 pt squircle with a 20 pt icon.
pub(crate) const CONTROL_PT: f32 = 40.0;
/// Its corner radius (`radius` 12).
pub(crate) const CONTROL_RADIUS: Radius = Radius(12.0);
/// A control's icon.
pub(crate) const CONTROL_ICON_PT: f32 = 20.0;
/// Leave: wider than the others, the one solid red.
pub(crate) const LEAVE_WIDTH_PT: f32 = 56.0;
/// Join's padding at its sides.
pub(crate) const JOIN_PAD_PT: f32 = 18.0;
/// Between the controls.
pub(crate) const CONTROL_GAP_PT: f32 = 8.0;
/// The divider before Leave: 1 × 24 pt.
pub(crate) const CONTROL_DIVIDER_PT: [f32; 2] = [1.0, 24.0];
/// The room each side of the divider.
pub(crate) const CONTROL_DIVIDER_MARGIN_PT: f32 = 4.0;
/// A person's row under a call channel in the list (§17.1).
pub(crate) const PARTICIPANT_ROW_HEIGHT_PT: f32 = 28.0;
/// Where a person's row starts: on the channel name's column.
pub(crate) const PARTICIPANT_INDENT_PT: f32 = 32.0;
/// At most this many people under a call channel; past it, "{n} more" opens the channel.
pub(crate) const PARTICIPANT_ROWS_MAX: usize = 5;
/// The avatar on a person's row (20 pt, `radius` 6). It carries no badge: marks sit at the
/// row's end.
pub(crate) const AVATAR_PARTICIPANT: AvatarSize = AvatarSize {
    side_pt: 20.0,
    radius: Radius(6.0),
    ring_pt: 0.0,
    mark_pt: 0.0,
    overhang_pt: 0.0,
    letter: TYPE_CAPTION_MEDIUM,
};
/// A row's talking ring: 1.5 pt, 1.5 pt out from the avatar.
pub(crate) const PARTICIPANT_RING_PT: f32 = 1.5;
/// A mark at the end of a person's row.
pub(crate) const PARTICIPANT_MARK_PT: f32 = 14.0;
/// The disc on the rail tile of the server you are in a call on: 18 pt, with `speaker`.
pub(crate) const RAIL_CALL_DISC_PT: f32 = 18.0;
/// Its `speaker` mark.
pub(crate) const RAIL_CALL_MARK_PT: f32 = 12.0;
/// The mark's ink on the green disc.
pub(crate) const RAIL_CALL_INK: Color = Color::BLACK;
/// How far the disc reaches past the tile's left and bottom edges.
pub(crate) const RAIL_CALL_OVERHANG_PT: f32 = 3.0;
/// The ring in the rail's colour around it.
pub(crate) const RAIL_CALL_RING_PT: f32 = 2.0;
/// The dot before "{n} in the call" on the title pill.
pub(crate) const TITLE_CALL_DOT_PT: f32 = 7.0;
/// The hairline before it.
pub(crate) const TITLE_CALL_DIVIDER_PT: f32 = 16.0;

/// A talker on the call pill (§17.3): 22 pt, `radius` 7, no badge.
pub(crate) const AVATAR_PILL_TALKER: AvatarSize = AvatarSize {
    side_pt: 22.0,
    radius: Radius(7.0),
    ring_pt: 0.0,
    mark_pt: 0.0,
    overhang_pt: 0.0,
    letter: TYPE_CAPTION_MEDIUM,
};
/// A pill talker's ring: 1.5 pt, 1.5 pt out from the avatar.
pub(crate) const PILL_TALKER_RING_PT: f32 = 1.5;
/// Between the pill's talkers: room for two rings.
pub(crate) const PILL_TALKER_GAP_PT: f32 = 4.0 * PILL_TALKER_RING_PT;
/// The pill's body (the talkers and the name) inside its padding, each side.
pub(crate) const PILL_BODY_PAD_PT: f32 = 6.0;
/// Between the talkers and the name.
pub(crate) const PILL_BODY_GAP_PT: f32 = 8.0;
/// Between the call's name and its count of people (§17.12).
pub(crate) const PILL_COUNT_GAP_PT: f32 = 6.0;
/// The call pill's buttons: 16 pt icons (§17.3) on the header pills' 28 pt buttons.
pub(crate) const PILL_CALL_ICON_PT: f32 = 16.0;
/// Between the call pill's buttons.
pub(crate) const PILL_CALL_GAP_PT: f32 = 2.0;
/// The hairline before the call pill's controls: 1 × 16 pt.
pub(crate) const PILL_HAIRLINE_PT: [f32; 2] = [1.0, 16.0];
/// The room each side of the hairline.
pub(crate) const PILL_HAIRLINE_MARGIN_PT: f32 = 4.0;
/// The collapsed pill's ring while someone talks.
pub(crate) const PILL_ICON_RING_PT: f32 = 2.0;
/// The call pill above your account (§17.3): two rows, the account pill's width.
pub(crate) const ACCOUNT_CALL_HEIGHT_PT: f32 = 48.0;
/// Its buttons.
pub(crate) const ACCOUNT_CALL_BUTTON_PT: f32 = 24.0;
/// The spinner before its second row's problem.
pub(crate) const ACCOUNT_CALL_SPINNER_PT: f32 = 12.0;
/// The call card: the pill stretched to it, or hung under the collapsed pill (§17.3).
pub(crate) const CALL_CARD_WIDTH_PT: f32 = 300.0;
/// The least room the hung card keeps from the window's edge.
pub(crate) const CALL_CARD_EDGE_PT: f32 = 8.0;
/// A person on the call card: 24 pt, `radius` 8, no badge (marks sit at the row's end).
pub(crate) const AVATAR_CARD_PERSON: AvatarSize = AvatarSize {
    side_pt: 24.0,
    radius: Radius(8.0),
    ring_pt: 0.0,
    mark_pt: 0.0,
    overhang_pt: 0.0,
    letter: TYPE_CAPTION_MEDIUM,
};
/// A person's row on the call card.
pub(crate) const CARD_PERSON_ROW_PT: f32 = 32.0;
/// The card's people, at most this tall (eight rows); more scroll.
pub(crate) const CARD_PEOPLE_MAX_PT: f32 = 8.0 * CARD_PERSON_ROW_PT;
/// A person's menu (§17.6), with their volume.
pub(crate) const PERSON_MENU_WIDTH_PT: f32 = 260.0;
/// The people list (§17.12) scrolls past this many rows.
pub(crate) const PEOPLE_LIST_ROWS_MAX: usize = 10;
/// The ⌄ at the stage microphone's right edge: its width, its icon and the hairline between
/// it and the microphone, in points (§17.2).
pub(crate) const DEVICES_CARET_PT: f32 = 20.0;
pub(crate) const DEVICES_CARET_ICON_PT: f32 = 14.0;
pub(crate) const DEVICES_SPLIT_PT: f32 = 1.0;
/// The devices menu's width, in points (§17.6).
pub(crate) const DEVICE_MENU_WIDTH_PT: f32 = 280.0;
/// A person's volume: 0 to 200 %, full in the middle, in steps of 5 %.
pub(crate) const VOLUME_MAX_PERCENT: u16 = 200;
pub(crate) const VOLUME_STEP_PERCENT: u16 = 5;
/// The volume slider's track and thumb.
pub(crate) const VOLUME_TRACK_PT: f32 = 4.0;
pub(crate) const VOLUME_THUMB_PT: f32 = 16.0;

/// The stage's colours (§17.2): a glass panel like the header pills, in the theme's own tokens
/// (Christian, 2026-11-30), so the stage, the call pill and the call's video read as one family.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StageInk {
    /// A control at rest.
    pub(crate) control: Color,
    /// A control under the pointer.
    pub(crate) control_hover: Color,
    /// A control's icon.
    pub(crate) icon: Color,
    /// The divider before Leave.
    pub(crate) divider: Color,
    /// Off where you'd expect on (mic, sound): `danger` washed at 16 %.
    pub(crate) off: Color,
    /// The icon of a control that is off.
    pub(crate) off_ink: Color,
    /// Leave: solid `danger` at L 0.64 in every theme, the one solid red.
    pub(crate) leave: Color,
    /// Leave under the pointer.
    pub(crate) leave_hover: Color,
    /// Leave's handset: white.
    pub(crate) on_leave: Color,
    /// Over Join under the pointer.
    pub(crate) join_hover: Color,
    /// The empty stage's mark tile, and "+n".
    pub(crate) tile: Color,
    /// A strip badge's disc, ringed in the panel's colour.
    pub(crate) badge: Color,
    /// A strip badge's mic-off mark.
    pub(crate) badge_ink: Color,
}

impl StageInk {
    /// The stage's colours in `look`'s theme.
    pub(crate) fn of(look: &Look) -> StageInk {
        let palette = &look.palette;
        // What sits on a pill sits on the stage: the header buttons' tones, for glass.
        let control = look.on_pill(palette.surface_pill_hover);
        StageInk {
            control,
            control_hover: look.on_pill(palette.line_pill),
            icon: palette.text_secondary,
            divider: palette.line_strong,
            off: palette.danger.alpha(CONTROL_OFF_ALPHA),
            off_ink: palette.danger,
            leave: oklch(0.64, 0.16, 25.0),
            leave_hover: oklch(0.58, 0.16, 25.0),
            on_leave: Color::WHITE,
            join_hover: Color::BLACK.alpha(JOIN_HOVER_ALPHA),
            tile: control,
            badge: palette.surface_pill,
            badge_ink: palette.danger,
        }
    }
}

/// How strongly an off control washes in `danger`.
const CONTROL_OFF_ALPHA: f32 = 0.16;
/// The shade over Join under the pointer.
const JOIN_HOVER_ALPHA: f32 = 0.08;
