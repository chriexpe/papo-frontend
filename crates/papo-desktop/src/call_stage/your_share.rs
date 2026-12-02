//! Your share on the stage (`docs/design.md` §17.2 "Your share"): never your live screen, which
//! would mirror itself, but a card on the tile's surface saying how it is sent (starting, sent,
//! or paused for the connection, as your camera's tile says of it), with Stop sharing. It takes the spotlight only by hand (`call_spotlight`). The tile around it is
//! `tiles`'s.

use rune::{El, col, el, icon, row, text};

use crate::design::{
    FOCUS_RING_PT, Look, SPACE_MD, SPACE_SM, TILE_CHIP_RADIUS, TYPE_SMALL, TYPE_SMALL_MEDIUM,
    TileInk,
};
use crate::icons::SCREEN_SHARE;
use crate::message_media::video_bar::glass;
use crate::shell::Shell;
use crate::strings;
use papo_sdk::ScreenTransmission;

/// The card's mark, in points.
const MARK_PT: f32 = 20.0;
/// Stop sharing's height, in points.
const STOP_PT: f32 = 28.0;

/// Your share alone in the call viewer: its own key, for its card's Stop sharing.
pub(crate) const VIEWER_YOUR_SHARE_KEY: &str = "call-viewer-your-share";

/// Your share filling the call viewer, sent as `share`: the card on the tiles' surface.
pub(crate) fn alone(share: Option<ScreenTransmission>, look: &Look) -> El {
    let ink = TileInk::of(look);
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(ink.surface)
        .child(card(VIEWER_YOUR_SHARE_KEY, share, &ink, look))
}

/// What the card says of your share: starting (nobody sees it yet), sent, or paused for the
/// connection (still shared, not sent).
pub(crate) fn said(share: Option<ScreenTransmission>) -> &'static str {
    match share {
        Some(ScreenTransmission::Sending) => strings::call_sharing(),
        Some(ScreenTransmission::SuspendedForBandwidth) => strings::call_camera_paused(),
        _ => strings::call_share_starting(),
    }
}

/// The key of Stop sharing on the card of the tile keyed `tile`.
pub(crate) fn stop_key(tile: &str) -> String {
    format!("{tile}-stop")
}

/// The card on the tile keyed `tile`: the share mark in the accent, what it says of the share
/// sent as `share`, Stop sharing.
pub(super) fn card(
    tile: &str,
    share: Option<ScreenTransmission>,
    ink: &TileInk,
    look: &Look,
) -> El {
    let stop = glass(
        row()
            .key(stop_key(tile))
            .h(STOP_PT)
            .px(look.space(SPACE_MD))
            .center()
            .radius(look.radius(TILE_CHIP_RADIUS))
            .role("button")
            .label(strings::call_stop_share())
            .focusable(true)
            .press_on_return()
            .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
            .on_press(|shell: &mut Shell| shell.call_share_pressed())
            .child(
                text(strings::call_stop_share())
                    .font(look.font(TYPE_SMALL_MEDIUM))
                    .color(ink.chip_ink)
                    .a11y_hidden(),
            ),
    );
    col()
        .gap(look.space(SPACE_SM))
        .center()
        .child(
            icon(&SCREEN_SHARE, MARK_PT)
                .color(look.palette.accent)
                .a11y_hidden(),
        )
        .child(
            text(said(share))
                .font(look.font(TYPE_SMALL))
                .color(ink.chip_ink)
                .max_lines(2)
                .a11y_hidden(),
        )
        .child(stop)
}
