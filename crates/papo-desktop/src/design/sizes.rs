//! The sizes of particular parts: the rail and channel pane (`docs/design.md`
//! §3 and §5), the server and account screens, their popup and menus (the
//! design project's "Onboarding and Sign In" page). Each is a design value in
//! points; views take them from here, never write their own.

use super::{Font, Radius, Space};

/// The server rail's width, in points.
pub(crate) const RAIL_WIDTH_PT: f32 = 60.0;
/// From one rail tile to the next, in points. Fixed like the rail's
/// width, so a dragged tile's steps stay whole tiles.
pub(crate) const RAIL_GAP_PT: f32 = 8.0;
/// A server's tile in the rail, in points square.
pub(crate) const RAIL_TILE_PT: f32 = 40.0;
/// `radius.icon`: a rail tile's corner radius, in points.
pub(crate) const RADIUS_ICON: Radius = Radius(12.0);
/// The bar beside the selected server's tile: its width and height, in points.
pub(crate) const RAIL_INDICATOR_PT: (f32, f32) = (4.0, 24.0);
/// `radius.indicator`: the selection bar's corner radius, in points.
pub(crate) const RADIUS_INDICATOR: Radius = Radius(3.0);
/// The outline of the rail's + tile, dashed, in points.
pub(crate) const ADD_TILE_OUTLINE_PT: f32 = 1.0;
/// The + tile's dashes and the gaps between them, in points.
pub(crate) const ADD_TILE_DASH_PT: (f32, f32) = (4.0, 3.0);
/// An icon on the rail, such as the + inside its tile, in points square
/// (`docs/design.md` §13).
pub(crate) const RAIL_ICON_PT: f32 = 20.0;
/// The short bar beside an unread server's tile: its width and height, in
/// points.
pub(crate) const RAIL_UNREAD_BAR_PT: (f32, f32) = (4.0, 8.0);
/// A mention badge's height, in points: a circle this wide for one or two
/// characters, a pill for more.
pub(crate) const MENTION_PILL_PT: f32 = 18.0;
/// The ring in the rail's colour around a tile's mention pill, in points.
pub(crate) const MENTION_PILL_RING_PT: f32 = 2.0;
/// How far a tile's mention pill sits past the tile's corner, in points.
pub(crate) const MENTION_PILL_OVERHANG_PT: f32 = 4.0;
/// The dot at the end of an unread channel's row, in points square.
pub(crate) const UNREAD_DOT_PT: f32 = 6.0;
/// The channel list's width, in points.
pub(crate) const SIDEBAR_WIDTH_PT: f32 = 232.0;
/// The widest the folded sidebar's pill writes its server's name, in points (§3, Narrow
/// windows); a longer name ends in an ellipsis. Capped rather than squeezed, so the header's
/// room for the call pill never moves with it.
pub(crate) const SIDEBAR_PILL_NAME_MAX_PT: f32 = 128.0;
/// A channel row's height, in points.
pub(crate) const CHANNEL_ROW_HEIGHT_PT: f32 = 32.0;
/// An icon in a row or a menu (a channel's # or speaker, an account's ✓),
/// in points square (`docs/design.md` §13).
pub(crate) const ROW_ICON_PT: f32 = 16.0;
/// An icon beside caption-sized text: in a boundary's chip, a code
/// block's "Copied", the reply bar's @ switch, in points square.
pub(crate) const CHIP_ICON_PT: f32 = 14.0;
/// The icon inside a pill's buttons (⇄, ⚙, Send), in points square
/// (`docs/design.md` §13).
pub(crate) const PILL_ICON_PT: f32 = 18.0;
/// The avatar in the server card and the account pill, in points square.
pub(crate) const PILL_AVATAR_PT: f32 = 24.0;
/// The server and account pills' height (`docs/design.md` §8: one height for
/// both, so what grows from them sits one gap away).
pub(crate) const PANE_PILL_HEIGHT: Space = Space(48.0);
/// A pill's icon buttons (⇄, ⚙), square.
pub(crate) const PILL_BUTTON_PT: f32 = 28.0;
/// How far ⇄'s unread marker sits out past its top-right corner.
pub(crate) const CORNER_MARKER_OVERHANG_PT: f32 = 4.0;
/// The width of the line between panes, in points.
pub(crate) const PANE_EDGE_PT: f32 = 1.0;
/// One row of a menu, in points tall.
pub(crate) const MENU_ROW_HEIGHT_PT: f32 = 32.0;
/// A context menu's width, in points.
pub(crate) const CONTEXT_MENU_WIDTH_PT: f32 = 200.0;
/// The message menu's width (`docs/design.md` §10: 200 to 280, sized for
/// Portuguese with its shortcuts).
pub(crate) const MESSAGE_MENU_WIDTH_PT: f32 = 260.0;
/// The confirm popup's width, in points.
pub(crate) const CONFIRM_WIDTH_PT: f32 = 360.0;

/// The server and account screens' column width, in points, in both hosts.
pub(crate) const FORM_WIDTH_PT: f32 = 340.0;
/// A form field's and a primary button's height, in points.
pub(crate) const FIELD_HEIGHT_PT: f32 = 40.0;
/// A form field's and a primary button's corner radius, in points.
pub(crate) const RADIUS_FIELD: Radius = Radius(10.0);
/// The height of a button inside a field (Show, Hide), in points.
pub(crate) const FIELD_BUTTON_HEIGHT_PT: f32 = 28.0;
/// The width of a field's outline, in points.
pub(crate) const FIELD_OUTLINE_PT: f32 = 1.0;
/// The opacity of a field that cannot take input while a request runs.
pub(crate) const FIELD_BUSY_OPACITY: f32 = 0.6;
/// The opacity of a button that cannot be pressed yet.
pub(crate) const BUTTON_DISABLED_OPACITY: f32 = 0.45;
/// The server's icon above the account steps, in points square.
pub(crate) const SERVER_ICON_PT: f32 = 56.0;
/// The server icon's corner radius, in points.
pub(crate) const RADIUS_SERVER_ICON: Radius = Radius(16.0);
/// A busy button's spinner, in points square.
pub(crate) const SPINNER_PT: f32 = 14.0;
/// The time a busy button's spinner takes to turn once, in seconds.
pub(crate) const SPINNER_PERIOD_S: f64 = 0.8;
/// The popup that hosts the server and account screens in the app, in points.
pub(crate) const POPUP_SIZE_PT: (f32, f32) = (460.0, 580.0);
/// The popup's padding, in points.
pub(crate) const POPUP_PADDING_PT: f32 = 32.0;
/// The popup's corner radius, in points.
pub(crate) const RADIUS_POPUP: Radius = Radius(16.0);
/// The popup's close button, in points square.
pub(crate) const POPUP_CLOSE_PT: f32 = 32.0;
/// The popup's close button's inset from the popup's corner, in points.
pub(crate) const POPUP_CLOSE_INSET_PT: f32 = 10.0;
/// The popup's shadow: its drop and its blur, in points.
pub(crate) const POPUP_SHADOW_PT: (f32, f32) = (24.0, 70.0);
/// A close cross inside its button, in points square.
pub(crate) const CROSS_PT: f32 = 16.0;
/// A keyboard focus ring: its width and its gap from the control, in points.
pub(crate) const FOCUS_RING_PT: (f32, f32) = (1.5, 2.0);
/// `radius.avatar`: a message avatar's corner radius (a rounded square), in
/// points.
pub(crate) const RADIUS_AVATAR: Radius = Radius(11.0);
/// The timeline's padding around its rows, in points (the mock's 12 px
/// sides).
pub(crate) const TIMELINE_INSET: Space = Space(12.0);
/// A date separator's hairlines, in points thick.
pub(crate) const DATE_RULE_PT: f32 = 1.0;
/// From a date separator's hairlines to its label, in points.
pub(crate) const DATE_RULE_GAP: Space = Space(12.0);
/// A skeleton row's text bars: their height and corner radius, in points.
pub(crate) const SKELETON_BAR_PT: (f32, f32) = (10.0, 5.0);
/// The widths of a skeleton row's name bar and text bar, as fractions of its
/// content column, for each of the three placeholder rows.
pub(crate) const SKELETON_WIDTHS: [(f32, f32); 3] = [(0.18, 0.62), (0.14, 0.45), (0.22, 0.7)];

/// A person's avatar at one size, and the presence badge on its bottom-right
/// corner (`docs/design.md` §10, Presence): the mark on a disc of the
/// surface the avatar sits on, overhanging the corner. In points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AvatarSize {
    pub(crate) side_pt: f32,
    /// `radius.avatar` (11 at the timeline's 34) scaled to this side.
    pub(crate) radius: Radius,
    /// The badge's disc, in the surface's colour.
    pub(crate) ring_pt: f32,
    /// The mark inside the disc.
    pub(crate) mark_pt: f32,
    /// How far the disc reaches past the avatar's right and bottom edges.
    pub(crate) overhang_pt: f32,
    /// The letter a person without a picture shows.
    pub(crate) letter: Font,
}

/// The avatar in a DM's title pill.
pub(crate) const AVATAR_TITLE: AvatarSize = AvatarSize {
    side_pt: 20.0,
    radius: Radius(7.0),
    ring_pt: 11.0,
    mark_pt: 8.0,
    overhang_pt: 3.0,
    letter: super::TYPE_CAPTION_MEDIUM,
};

/// The avatar on a DM row.
pub(crate) const AVATAR_ROW: AvatarSize = AvatarSize {
    side_pt: 32.0,
    radius: Radius(10.0),
    ring_pt: 14.0,
    mark_pt: 10.0,
    overhang_pt: 3.0,
    letter: super::TYPE_SMALL_MEDIUM,
};

/// The avatar on a profile card or pane.
pub(crate) const AVATAR_CARD: AvatarSize = AvatarSize {
    side_pt: 64.0,
    radius: Radius(20.0),
    ring_pt: 22.0,
    mark_pt: 16.0,
    overhang_pt: 4.0,
    letter: super::TYPE_DISPLAY,
};

/// A direct conversation's row in Direct, in points tall.
pub(crate) const DM_ROW_HEIGHT_PT: f32 = 44.0;

/// The typing line over the composer, in points tall: `type.small`'s line.
pub(crate) const TYPING_LINE_PT: f32 = 18.0;
/// A typing line's dot, in points square.
pub(crate) const TYPING_DOT_PT: f32 = 4.0;
/// The typing line's dots' pulse: one dot after another over this period,
/// in seconds.
pub(crate) const TYPING_PULSE_S: f64 = 1.2;

/// The members pane's width, which a DM's profile pane takes, in points.
pub(crate) const MEMBERS_WIDTH_PT: f32 = 214.0;
/// A member's row in the members pane, in points tall (`docs/design.md` §10).
pub(crate) const MEMBER_ROW_PT: f32 = 40.0;
/// A group's header in the members pane, in points tall: a caption line with the reference's
/// 6 pt above and 4 pt below, rounded up.
pub(crate) const MEMBER_HEADER_PT: f32 = 28.0;
