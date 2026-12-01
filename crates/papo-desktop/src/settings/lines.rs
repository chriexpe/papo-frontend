//! The line a row shows under its tile (`docs/design.md` §8, Rows): the danger line of a save
//! that failed, with Try again; Trusted domains' line for what its field refused; Start at
//! login's muted line while the system asks or after the person said no.
//!
//! Owns these lines' look; which one shows is `controls`'.

use rune::{El, el, row, text};

use super::RowId;
use super::rows::AtLoginNote;
use crate::design::settings::ROW_INSET_PT;
use crate::design::{FOCUS_RING_PT, Look, SPACE_MD, TYPE_SMALL, TYPE_SMALL_MEDIUM};
use crate::shell::Shell;
use crate::strings;

/// Trusted domains' line when what its field held was refused.
pub(super) fn refused_line(look: &Look) -> El {
    el().px(ROW_INSET_PT).role("alert").child(
        text(strings::settings_trusted_invalid())
            .font(look.font(TYPE_SMALL))
            .color(look.palette.danger),
    )
}

/// The danger line of a row whose save failed, with Try again.
pub(super) fn failed_line(setting_id: RowId, look: &Look) -> El {
    row()
        .px(ROW_INSET_PT)
        .gap(look.space(SPACE_MD))
        .role("alert")
        .child(
            text(match setting_id {
                RowId::ClearCache => strings::settings_clear_cache_failed(),
                RowId::StartAtLogin => strings::settings_start_at_login_failed(),
                _ => strings::settings_save_failed(),
            })
            .font(look.font(TYPE_SMALL))
            .color(look.palette.danger),
        )
        .child(
            text(strings::settings_save_retry())
                .key("settings-retry")
                .font(look.font(TYPE_SMALL_MEDIUM))
                .color(look.palette.danger)
                .role("button")
                .focusable(true)
                .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
                .on_press_tx(|shell: &mut Shell, tx| shell.settings_retry(tx)),
        )
}

/// Start at login's line while the system asks, or after the person said
/// no: their choice, not a fault, so muted and without Try again.
pub(super) fn at_login_line(note: AtLoginNote, look: &Look) -> El {
    let line = match note {
        AtLoginNote::Waiting => strings::settings_start_at_login_waiting(),
        AtLoginNote::Declined => strings::settings_start_at_login_declined(),
    };
    el().px(ROW_INSET_PT).role("status").child(
        text(line)
            .font(look.font(TYPE_SMALL))
            .color(look.palette.text_muted),
    )
}
