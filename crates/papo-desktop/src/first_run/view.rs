//! The first run's views (`docs/design.md` §7): the Appearance step, a settings column on the
//! left and the showroom on the right, and the "← Appearance" link the server step adds.
//!
//! The column is the settings panel's own page (`settings::view::first_run_column`), Language
//! first, with Continue held at its foot so the sub-pages and larger text never push it away;
//! what Continue and the link do is the shell's (`shell/first_run.rs`).

use rune::{El, col, icon, row, text};

use crate::design::{
    FOCUS_RING_PT, Look, ROW_ICON_PT, SPACE_LG, SPACE_SM, Surfaces, TYPE_SMALL_MEDIUM,
};
use crate::icons::ARROW_LEFT;
use crate::shell::Shell;
use crate::strings;

/// The settings column's width, in points: the panel's body width, so its rows lay out as in
/// Settings.
const COLUMN_WIDTH_PT: f32 = 440.0;

/// The key of the Appearance step's Continue.
pub(crate) const CONTINUE_KEY: &str = "first-run-continue";
/// The key of the server step's "← Appearance".
pub(crate) const BACK_KEY: &str = "first-run-back";

/// The Appearance step: `column` (the settings page) with Continue under it, beside `showroom`
/// when the window has room for it.
pub(crate) fn appearance_step(column: El, showroom: Option<El>, look: &Look) -> El {
    let foot = col()
        .w_full()
        .px(look.space(SPACE_LG) * 2.0)
        .py(look.space(SPACE_LG))
        .child(crate::sign_in::controls::primary_button(
            CONTINUE_KEY,
            strings::first_run_continue(),
            strings::first_run_continue(),
            false,
            true,
            Shell::first_run_continue,
            look,
        ));
    let side = col()
        .key("first-run-appearance")
        .role("region")
        .label(strings::settings_appearance());
    // Alone, the column takes the window.
    let side = if showroom.is_some() {
        side.w(COLUMN_WIDTH_PT)
    } else {
        side.w_full()
    };
    let side = side
        .h_full()
        .panel_surface(look)
        .child(col().w_full().grow(1.0).min_h(0.0).child(column))
        .child(foot);
    row()
        .w_full()
        .h_full()
        .child(side)
        .children(showroom.map(|showroom| col().grow(1.0).min_w(0.0).h_full().child(showroom)))
}

/// The server step's way back to Appearance, at the window's top left (the mock's dim link).
pub(crate) fn back_to_appearance(look: &Look) -> El {
    row()
        .key(BACK_KEY)
        .pin(
            Some(look.space(SPACE_LG)),
            Some(look.space(SPACE_LG)),
            None,
            None,
        )
        .gap(look.space(SPACE_SM))
        .center_y()
        .role("button")
        .label(strings::first_run_back_to_appearance())
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(|shell: &mut Shell, tx| shell.first_run_back(tx))
        .child(
            icon(&ARROW_LEFT, ROW_ICON_PT)
                .color(look.palette.text_secondary)
                .a11y_hidden(),
        )
        .child(
            text(strings::first_run_back_to_appearance())
                .font(look.font(TYPE_SMALL_MEDIUM))
                .color(look.palette.text_secondary),
        )
}
