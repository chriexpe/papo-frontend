//! A list item that opens its page and moves among its siblings (`docs/design.md` §8, Rows:
//! "List item | a button, ↑ ↓, or ›"): a channel or category on Server settings › Channels.
//!
//! Owns the row's look; moving is the shell's (`Shell::settings_move`).

use rune::{El, el, icon};

use super::RowId;
use crate::design::{FOCUS_RING_PT, Look, ROW_ICON_PT};
use crate::icons::CHEVRON_RIGHT;
use crate::shell::Shell;
use crate::strings;

/// A list item that opens `page`, its `value` before ›, with ↑ ↓ where `can` says it moves.
pub(super) fn view(
    line: El,
    id: RowId,
    title: &str,
    spoken: &str,
    (page, value): (super::PageId, &str),
    [up, down]: [bool; 2],
    look: &Look,
) -> El {
    super::controls::pressable(line, look)
        .role("link")
        .label(format!("{spoken}, {value}"))
        .on_press_tx(move |shell: &mut Shell, tx| shell.settings_page(page, tx))
        .child(super::controls::value_text(value, look))
        .child(move_button(id, title, -1, up, look))
        .child(move_button(id, title, 1, down, look))
        .child(icon(&CHEVRON_RIGHT, ROW_ICON_PT).color(look.palette.text_muted))
}

/// ↑ or ↓ on a list item (`by` −1 or 1): moves it among its siblings, at once; left out where
/// it can't move, its place kept so the column stays aligned.
fn move_button(id: RowId, name: &str, by: i8, can: bool, look: &Look) -> El {
    let (shape, label) = if by < 0 {
        (
            &crate::icons::ARROW_UP,
            strings::server_move_up(name.trim()),
        )
    } else {
        (
            &crate::icons::ARROW_DOWN,
            strings::server_move_down(name.trim()),
        )
    };
    let side = crate::design::PILL_BUTTON_PT;
    let button = el().key(format!("{}-move-{by}", id.key())).size(side, side);
    if !can {
        return button.a11y_hidden();
    }
    button
        .center()
        .radius(side / 2.0)
        .hover(look.palette.surface_hover)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(move |shell: &mut Shell, tx| shell.settings_move(id, by, tx))
        .child(icon(shape, ROW_ICON_PT).color(look.palette.text_secondary))
}
