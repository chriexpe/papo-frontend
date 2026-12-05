//! What a received message's row answers (`docs/design.md` §10): its menu, its place for the
//! reading anchor, the pointer and the keyboard on it (the hover bar, Ctrl+A, its emoji playing),
//! a press that nothing in it took, and its keys.
//!
//! Owns the handlers; the row's look is `message_row`'s, what each does the host's.

use papo_sdk::Uuid;
use rune::El;

use super::TimelineKey;
use super::view::TimelineHost;

/// A received message's row `message` (in timeline `key`, message `id`) with what it answers:
/// its menu, its place for the reading anchor, the pointer and the keyboard on it, a press that
/// nothing in it took, and its keys.
pub(super) fn history_handlers<S: TimelineHost>(message: El, key: TimelineKey, id: Uuid) -> El {
    message
        .on_secondary_press(move |host: &mut S, press, tx| {
            host.message_menu_requested(key, id, Some([press.x, press.y]), tx);
        })
        .on_layout_tx(move |host: &mut S, rect, tx| {
            host.row_moved(key, id, [rect[1], rect[1] + rect[3]], tx);
            tx.live_only();
        })
        // Ctrl+A selects the message under the pointer.
        .on_hover_change(move |host: &mut S, hovered, tx| {
            if !host.message_hovered(key, id, hovered) {
                tx.live_only();
            }
        })
        // The keyboard on it plays its emoji as the pointer does.
        .on_focus_change(move |host: &mut S, focused, tx| {
            if !host.message_focused(key, id, focused) {
                tx.live_only();
            }
        })
        // A press anywhere on the message that nothing in it took
        // (text, a link, the bar): the conversation was pressed.
        // The row stays a list item, and still takes the keyboard.
        .on_background_press_tx(move |host: &mut S, _tx| host.message_pressed(key))
        .focusable(true)
        // Only the keyboard focuses a message (Christian,
        // 2026-11-22): a click leaves the keyboard where it was.
        .preserve_focus_on_press(true)
        .on_key(move |host: &mut S, event, tx| host.message_key(key, id, event, tx))
}
