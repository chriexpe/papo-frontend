//! The call pill above your account (`docs/design.md` §17.3), one gap over the account pill
//! and as wide: 48 pt on two rows. The first holds the call's name at 600, Go to the call, the
//! layout picker, a hairline, the microphone, the camera and Leave on 24 pt buttons; the
//! second, in `type.caption`, the server and the round trip, swapped for the problem in its
//! colour. An ending keeps the name and puts its retry and ✕ in place of the
//! buttons, its line under it. The name and the line open the card, which grows upward.
//!
//! Until Settings › Voice and video › Call controls (A3.3) chooses one, it shows together with
//! the floating pill. Owns this pill's look; what it shows is `call::pill`'s, the card
//! `call_card`'s, the presses the shell's.

use rune::{El, LoopSpec, col, icon, row, text};

use super::ending;
use super::parts::{camera, hairline, leave, mic, problem_colour, views};
use crate::call::pill::{Pill, PillCall};
use crate::design::{
    ACCOUNT_CALL_BUTTON_PT, ACCOUNT_CALL_HEIGHT_PT, ACCOUNT_CALL_SPINNER_PT, FOCUS_RING_PT, Look,
    PILL_CALL_GAP_PT, RADIUS_PILL, SPACE_MD, SPACE_XS, SPINNER_PERIOD_S, Surfaces,
    TYPE_BODY_STRONG, TYPE_CAPTION,
};
use crate::icons::SPINNER;
use crate::shell::Shell;
use crate::strings;

/// The element key of the pill above the account.
pub(crate) const ACCOUNT_CALL_KEY: &str = "call-account";
/// The prefix of its parts' keys; the card's copy of its rows has its own.
pub(crate) const ACCOUNT_PREFIX: &str = "call-account";

/// What the pill above the account draws.
pub(crate) struct ShownAccountPill<'a> {
    pub(crate) pill: &'a Pill,
    /// The call's channel and server, by name.
    pub(crate) channel: &'a str,
    pub(crate) server: &'a str,
    /// The call's round trip, once measured.
    pub(crate) round_trip_ms: Option<u32>,
    /// Its card is open.
    pub(crate) card_open: bool,
}

/// The pill above the account.
pub(crate) fn view(shown: &ShownAccountPill<'_>, look: &Look) -> El {
    col()
        .key(ACCOUNT_CALL_KEY)
        .w_full()
        .h(ACCOUNT_CALL_HEIGHT_PT)
        .px(look.space(SPACE_MD))
        .justify_center()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("group")
        .label(strings::call_pill_label(shown.channel, shown.server, None))
        .children(rows(shown, ACCOUNT_PREFIX, look))
}

/// Its two rows, their keys under `prefix`: the pill's own, or the card's over it.
pub(crate) fn rows(shown: &ShownAccountPill<'_>, prefix: &str, look: &Look) -> [El; 2] {
    let (buttons, line) = match shown.pill {
        Pill::Call(call) => (controls(call, prefix, look), call_line(call, shown, look)),
        Pill::Ended(ended) => {
            let (words, colour) = ending::words(ended, shown.channel, look);
            let buttons = ending::buttons(ended, prefix, ACCOUNT_CALL_BUTTON_PT, look);
            let line = text(words)
                .font(look.font(TYPE_CAPTION))
                .color(colour)
                .max_lines(1)
                .role("status");
            (buttons, line)
        }
    };
    let opens = matches!(shown.pill, Pill::Call(_));
    let mut name = text(shown.channel)
        .key(format!("{prefix}-body"))
        .font(look.font(TYPE_BODY_STRONG))
        .color(look.palette.text_primary)
        .max_lines(1)
        .grow(1.0)
        .min_w(0.0);
    let mut line = row()
        .w_full()
        .gap(look.space(SPACE_XS))
        .center_y()
        .child(line);
    if opens {
        name = name
            .role("button")
            .label(strings::call_details())
            .expanded(shown.card_open)
            .focusable(true)
            .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
            .on_press_tx(|shell: &mut Shell, tx| shell.call_account_body_pressed(tx));
        line = line.on_press_tx(|shell: &mut Shell, tx| shell.call_account_body_pressed(tx));
    }
    [
        row()
            .w_full()
            .h(ACCOUNT_CALL_BUTTON_PT)
            .gap(PILL_CALL_GAP_PT)
            .center_y()
            .child(name)
            .children(buttons),
        line,
    ]
}

/// Go to the call and the layout picker, the hairline, the microphone, the camera and Leave.
fn controls(call: &PillCall, prefix: &str, look: &Look) -> Vec<El> {
    let mut controls = views(call, prefix, ACCOUNT_CALL_BUTTON_PT, look);
    controls.extend([
        hairline(look),
        mic(call.audio, prefix, ACCOUNT_CALL_BUTTON_PT, look),
        camera(call.camera_on, prefix, ACCOUNT_CALL_BUTTON_PT, look),
        leave(call, prefix, ACCOUNT_CALL_BUTTON_PT, look),
    ]);
    controls
}

/// The second row of a call under way: "{server} · {ms} ms", or the problem (with its ring
/// while something is under way).
fn call_line(call: &PillCall, shown: &ShownAccountPill<'_>, look: &Look) -> El {
    if let Some(problem) = call.problem {
        let colour = problem_colour(problem, look);
        let ring = problem.ringed().then(|| {
            icon(&SPINNER, ACCOUNT_CALL_SPINNER_PT)
                .color(colour)
                .looping(LoopSpec::rotation(SPINNER_PERIOD_S))
                .a11y_hidden()
        });
        return row()
            .gap(look.space(SPACE_XS))
            .center_y()
            .role("status")
            .children(ring)
            .child(
                text(super::name_slot(call, shown.channel))
                    .font(look.font(TYPE_CAPTION))
                    .color(colour)
                    .max_lines(1),
            );
    }
    let words = shown.round_trip_ms.map_or_else(
        || shown.server.to_owned(),
        |round_trip_ms| strings::call_server_trip(shown.server, round_trip_ms),
    );
    text(words)
        .font(look.font(TYPE_CAPTION))
        .color(look.palette.text_muted)
        .max_lines(1)
}
