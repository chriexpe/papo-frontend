//! A call's ending on its pill (`docs/design.md` §17.3): the line, by the SDK's reason, and its
//! Try again or Rejoin and ✕ in place of the buttons. "You left" has no ✕: it goes when you
//! move on. The floating pill draws it on one row; the pill above the account (`account`)
//! under the call's name.
//!
//! Owns the ending's words, colours and buttons; which ending shows is `call::pill`'s.

use papo_sdk::{AccountId, CallAttemptId};
use rune::{Color, El, row, text};

use super::{PILL_DISMISS_KEY, PILL_RETRY_KEY, button_radius, pad_pt, parts, surface};
use crate::call::pill::PillEnding;
use crate::call::{Ending, Retry};
use crate::design::{
    FOCUS_RING_PT, Look, PILL_BUTTON_PT, PILL_CALL_ICON_PT, SPACE_MD, TYPE_BODY_STRONG, TYPE_SMALL,
};
use crate::icons::X;
use crate::shell::Shell;
use crate::strings;

/// The ending's line and its colour: a failure in `danger`, the rest in the secondary text.
pub(super) fn words(ending: &PillEnding, channel: &str, look: &Look) -> (String, Color) {
    match ending.ending {
        Ending::Left => (strings::call_left(channel), look.palette.text_secondary),
        Ending::Setback(setback) => {
            let colour = if setback.failed() {
                look.palette.danger
            } else {
                look.palette.text_secondary
            };
            (strings::call_setback(setback).to_owned(), colour)
        }
    }
}

/// The floating pill of an ending: its line, then its retry and ✕.
pub(super) fn floating(ending: &PillEnding, channel: &str, look: &Look) -> El {
    let (line, colour) = words(ending, channel, look);
    let line = text(line)
        .font(look.font(TYPE_BODY_STRONG))
        .color(colour)
        .max_lines(1)
        .shrink()
        .min_w(0.0)
        .role("status");
    surface(look)
        .pl(look.space(SPACE_MD))
        .pr(pad_pt(look))
        .gap(look.space(SPACE_MD))
        .child(line)
        .children(buttons(ending, "", PILL_BUTTON_PT, look))
}

/// The ending's retry, where it offers one, and its ✕, `side_pt` tall, their keys under
/// `prefix`.
pub(super) fn buttons(ending: &PillEnding, prefix: &str, side_pt: f32, look: &Look) -> Vec<El> {
    let (account, attempt) = (ending.account, ending.attempt);
    let retry = ending
        .retry
        .map(|retry| retry_button(retry, account, attempt, prefix, side_pt, look));
    let dismiss = matches!(ending.ending, Ending::Setback(_)).then(|| {
        parts::pill_button(format!("{prefix}{PILL_DISMISS_KEY}"), side_pt, look)
            .label(strings::dismiss())
            .on_press(move |shell: &mut Shell| shell.call_ending_dismissed(account, attempt))
            .child(
                rune::icon(&X, PILL_CALL_ICON_PT)
                    .color(look.palette.text_secondary)
                    .a11y_hidden(),
            )
    });
    retry.into_iter().chain(dismiss).collect()
}

/// Try again or Rejoin: a quiet button on the pill.
fn retry_button(
    retry: Retry,
    account: AccountId,
    attempt: CallAttemptId,
    prefix: &str,
    side_pt: f32,
    look: &Look,
) -> El {
    row()
        .key(format!("{prefix}{PILL_RETRY_KEY}"))
        .h(side_pt)
        .px(look.space(SPACE_MD))
        .center()
        .radius(button_radius(look) * side_pt / PILL_BUTTON_PT)
        .fill(look.on_pill(look.palette.surface_pill_hover))
        .hover_fill(look.on_pill(look.palette.line_pill))
        .role("button")
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press(move |shell: &mut Shell| shell.call_retry_pressed(account, attempt))
        .child(
            text(strings::call_retry(retry))
                .font(look.font(TYPE_SMALL))
                .color(look.palette.text_primary),
        )
}
