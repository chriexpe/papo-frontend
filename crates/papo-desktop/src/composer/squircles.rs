//! The squircles beside the text pill (`docs/design.md` §3 Composer): the paperclip (§14.1)
//! and the voice message's 🎙, which is ■ Stop while its conversation records (the recorder
//! Christian approved on 2026-12-03). Each is left out while it can't be used, never greyed
//! (§10).

use rune::{El, KeyEvent, el, icon, row};

use super::recorder_view::{RecorderLook, RecorderShown};
use crate::design::{
    COMPOSER_HEIGHT, FOCUS_RING_PT, Look, PILL_ICON_PT, RADIUS_PILL, RECORDER_STOP_PT, Surfaces,
};
use crate::icons::{MIC, PAPERCLIP};
use crate::shell::Shell;
use crate::strings;
use crate::tooltip::Tooltipped;

/// The element key of the paperclip squircle.
pub(crate) const ATTACH_KEY: &str = "composer-attach";

/// The element key of 🎙, and of ■ in its place, so the keyboard stays on it.
pub(crate) const RECORD_KEY: &str = "composer-record";

/// The squircles shown: the paperclip unless a message is edited, 🎙 or ■ as `recorder` says.
pub(crate) fn squircles(editing: bool, recorder: RecorderLook<'_>, look: &Look) -> Vec<El> {
    let mut squircles = Vec::new();
    if !editing {
        squircles.push(paperclip(look));
    }
    match recorder {
        RecorderLook::Hidden => {}
        RecorderLook::Ready => squircles.push(microphone(look)),
        RecorderLook::Active { shown, .. } => squircles.push(stop(shown, look)),
    }
    squircles
}

/// The paperclip: the system's file chooser.
fn paperclip(look: &Look) -> El {
    squircle(ATTACH_KEY, look)
        .label(strings::attach_button())
        .tooltip::<Shell>(
            ATTACH_KEY,
            strings::attach_button(),
            &[strings::shortcut_attach()],
        )
        .on_press_tx(|shell: &mut Shell, tx| shell.attach_pressed(tx))
        .child(
            icon(&PAPERCLIP, PILL_ICON_PT)
                .color(look.palette.text_secondary)
                .group_color(look.palette.text_primary),
        )
}

/// 🎙: records a voice message for this conversation.
fn microphone(look: &Look) -> El {
    squircle(RECORD_KEY, look)
        .label(strings::record_button())
        .tooltip::<Shell>(RECORD_KEY, strings::record_button(), &[])
        .on_press_tx(Shell::record_pressed)
        .child(
            icon(&MIC, PILL_ICON_PT)
                .color(look.palette.text_secondary)
                .group_color(look.palette.text_primary),
        )
}

/// ■ in 🎙's place: stops the recording into the tray. Escape here discards it, as on the
/// recorder.
fn stop(shown: &RecorderShown, look: &Look) -> El {
    let button = squircle(RECORD_KEY, look)
        .label(strings::record_stop())
        .tooltip::<Shell>(RECORD_KEY, strings::record_stop(), &[])
        .on_key(|shell: &mut Shell, key: &KeyEvent, tx| shell.recorder_key(key, tx))
        .child(
            el().size(RECORDER_STOP_PT, RECORDER_STOP_PT)
                .radius(RECORDER_STOP_PT / 4.0)
                .fill(look.palette.danger),
        );
    if shown.stoppable() {
        button.on_press_tx(Shell::record_pressed)
    } else {
        button.disabled(true)
    }
}

/// A squircle's shape and behaviour: the composer's height, the pill's surface and ring.
fn squircle(key: &'static str, look: &Look) -> El {
    let side = look.space(COMPOSER_HEIGHT);
    row()
        .key(key)
        .size(side, side)
        .center()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("button")
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .hover_group()
}
