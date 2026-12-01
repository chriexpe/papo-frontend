//! The call pill (`docs/design.md` §17.3): while you are in a call, its controls in the header,
//! one gap after the title pill, on every server and in every conversation but the call's own
//! channel (there the stage is the call). Left to right: who is talking, the call's name, a
//! hairline, the microphone and Leave. A problem replaces the talkers and the name; an ending
//! replaces the whole pill with its line, its retry and ✕.
//!
//! When the header gets tight the pill sheds, in order: the name, who is talking, then the
//! controls, leaving the call icon. It sheds by the room the header leaves it, measured from
//! the parts' own widths, never from its own laid-out width, so it never goes back and forth.
//! Video, Show the call here and the camera come with slice B; they are left out, not greyed.
//!
//! Owns the pill's look, its parts (which the card's first row shares, `call_card`) and the
//! shedding rule; what it shows is `call::pill`'s, what its presses do the shell's
//! (`shell/call_pill.rs`).

mod parts;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use rune::{El, row, text};

use crate::avatar_photos::AvatarPhotos;
use crate::call::pill::{Pill, PillCall, PillEnding};
use crate::call::{Ending, Retry};
use crate::design::{
    FOCUS_RING_PT, HEADER_PILL_HEIGHT, Look, PILL_BUTTON_PT, PILL_CALL_GAP_PT,
    PILL_HAIRLINE_MARGIN_PT, PILL_HAIRLINE_PT, PILL_ICON_RING_PT, RADIUS_PILL, SPACE_LG, SPACE_MD,
    Surfaces, TYPE_BODY_STRONG, TYPE_SMALL,
};
use crate::icons::X;
use crate::shell::Shell;
use crate::strings;
pub(crate) use parts::{Parts, call_row, name_slot};

/// The element key of the pill (and of the collapsed call icon).
pub(crate) const CALL_PILL_KEY: &str = "call-pill";
/// The prefix of the pill's own parts' keys; the card's first row has its own.
pub(crate) const PILL_PREFIX: &str = "call-pill";
/// The element key of an ending's Try again or Rejoin.
pub(crate) const PILL_RETRY_KEY: &str = "call-pill-retry";
/// The element key of an ending's ✕.
pub(crate) const PILL_DISMISS_KEY: &str = "call-pill-dismiss";

/// How much the pill has shed, least first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Shed {
    /// Everything shows.
    Nothing,
    /// The name went.
    Name,
    /// Who is talking went too: the call icon stands for the body.
    Talkers,
    /// Only the call icon is left.
    Everything,
}

impl Shed {
    /// The parts the pill still shows.
    pub(crate) fn parts(self) -> Parts {
        Parts {
            talkers: self < Shed::Talkers,
            name: self < Shed::Name,
            controls: self < Shed::Everything,
        }
    }
}

/// What the pill's shedding and the card's place read, as last laid out (Rune's layout
/// reads, which settle rather than go back and forth).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PillRoom {
    /// The header's row of pills, in window points.
    pub(crate) header: Option<[f32; 4]>,
    /// The title pill as wide as its own name, without the description beside it.
    pub(crate) title_pt: Option<f32>,
    /// The actions pill; none while a panel takes its place.
    pub(crate) actions_pt: Option<f32>,
    /// The pill itself, in window points.
    pub(crate) pill: Option<[f32; 4]>,
}

impl PillRoom {
    /// The room between the title pill and the actions pill, a gap from each.
    pub(crate) fn available_pt(&self, look: &Look) -> Option<f32> {
        let [_, _, width, _] = self.header?;
        let gap = look.space(SPACE_LG);
        // The header row's own padding each side, and a gap either side of the pill.
        Some(width - 4.0 * gap - self.title_pt? - self.actions_pt.unwrap_or(0.0))
    }
}

/// How much `call`'s pill sheds in `room`, its name slot's texts as wide as `slots` says: the
/// least that fits; nothing while the room is not known yet.
pub(crate) fn shed(
    call: &PillCall,
    channel: &str,
    room: &PillRoom,
    slots: &HashMap<String, f32>,
    look: &Look,
) -> Shed {
    let Some(available) = room.available_pt(look) else {
        return Shed::Nothing;
    };
    let slot = name_slot(call, channel);
    // A text not laid out yet counts as fitting: it is measured the frame it shows.
    let slot_pt = slots.get(slot.as_str()).copied().unwrap_or(0.0);
    [Shed::Nothing, Shed::Name, Shed::Talkers]
        .into_iter()
        .find(|shed| width_pt(call, shed.parts(), slot_pt, look) <= available)
        .unwrap_or(Shed::Everything)
}

/// The pill's width showing `parts` of `call`, its name slot `slot_pt` wide.
pub(crate) fn width_pt(call: &PillCall, parts: Parts, slot_pt: f32, look: &Look) -> f32 {
    let pad = pad_pt(look);
    let controls = if parts.controls {
        2.0 * PILL_CALL_GAP_PT
            + PILL_HAIRLINE_PT[0]
            + 2.0 * PILL_HAIRLINE_MARGIN_PT
            + 2.0 * PILL_BUTTON_PT
    } else {
        0.0
    };
    2.0 * pad + parts::body_pt(call, parts, slot_pt) + controls
}

/// The padding around the pill's 28 pt buttons, so they sit in its height.
pub(crate) fn pad_pt(look: &Look) -> f32 {
    ((look.space(HEADER_PILL_HEIGHT) - PILL_BUTTON_PT) / 2.0).max(0.0)
}

/// The corner radius of a button on the pill: concentric with it.
pub(crate) fn button_radius(look: &Look) -> f32 {
    Look::nested_radius(look.radius(RADIUS_PILL), pad_pt(look))
}

/// What the pill draws, and with what.
pub(crate) struct ShownPill<'a> {
    pub(crate) pill: &'a Pill,
    /// The call's channel and server, by name.
    pub(crate) channel: &'a str,
    pub(crate) server: &'a str,
    pub(crate) shed: Shed,
    pub(crate) photos: &'a AvatarPhotos,
    /// Its card is open.
    pub(crate) card_open: bool,
}

/// The pill.
pub(crate) fn view(shown: &ShownPill<'_>, look: &Look) -> El {
    let pill = match shown.pill {
        Pill::Call(call) if shown.shed == Shed::Everything => collapsed(call, shown, look),
        Pill::Call(call) => {
            let parts = shown.shed.parts();
            surface(look)
                .px(pad_pt(look))
                .gap(PILL_CALL_GAP_PT)
                .children(call_row(
                    call,
                    parts,
                    PILL_PREFIX,
                    shown.channel,
                    shown.card_open,
                    shown.photos,
                    look,
                ))
        }
        Pill::Ended(ending) => ended(ending, shown.channel, look),
    };
    let talking = match shown.pill {
        Pill::Call(call) => call
            .talkers
            .iter()
            .find(|person| person.talking)
            .and_then(|person| person.name.clone()),
        Pill::Ended(_) => None,
    };
    pill.key(CALL_PILL_KEY)
        .label(strings::call_pill_label(
            shown.channel,
            shown.server,
            talking.as_deref(),
        ))
        // Who talks holds while the pointer is on it, so it never moves under the pointer.
        .on_hover_change(|shell: &mut Shell, on, _tx| shell.call_pill_hovered(on))
}

/// The pill's glass, the header pills' height.
fn surface(look: &Look) -> El {
    row()
        .h(look.space(HEADER_PILL_HEIGHT))
        .center_y()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("group")
}

/// All shed: the call icon, a 36 pt pill ringed while someone talks and tinted `danger` while
/// your microphone is off. A press opens the card under it.
fn collapsed(call: &PillCall, shown: &ShownPill<'_>, look: &Look) -> El {
    let side = look.space(HEADER_PILL_HEIGHT);
    let mut pill = surface(look)
        .w(side)
        .center()
        .role("button")
        .expanded(shown.card_open)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .hover(look.on_pill(look.palette.surface_pill_hover))
        .on_press_tx(|shell: &mut Shell, tx| shell.call_pill_body_pressed(tx))
        .child(parts::call_mark(call, look));
    if call.ringed {
        pill = pill.outline(PILL_ICON_RING_PT, 0.0, look.palette.call_speaking);
    }
    pill
}

/// A call that ended: its line, then its retry and ✕ in place of the buttons. "You left"
/// has no ✕: it goes when you move on.
fn ended(ending: &PillEnding, channel: &str, look: &Look) -> El {
    let (words, colour) = match ending.ending {
        Ending::Left => (strings::call_left(channel), look.palette.text_secondary),
        Ending::Setback(setback) => {
            let colour = if setback.failed() {
                look.palette.danger
            } else {
                look.palette.text_secondary
            };
            (strings::call_setback(setback).to_owned(), colour)
        }
    };
    let (account, attempt) = (ending.account, ending.attempt);
    let line = text(words)
        .font(look.font(TYPE_BODY_STRONG))
        .color(colour)
        .max_lines(1)
        .shrink()
        .min_w(0.0)
        .role("status");
    let retry = ending
        .retry
        .map(|retry| retry_button(retry, account, attempt, look));
    let dismiss = matches!(ending.ending, Ending::Setback(_)).then(|| {
        parts::pill_button(PILL_DISMISS_KEY, look)
            .label(strings::dismiss())
            .on_press(move |shell: &mut Shell| shell.call_ending_dismissed(account, attempt))
            .child(
                rune::icon(&X, crate::design::PILL_CALL_ICON_PT)
                    .color(look.palette.text_secondary)
                    .a11y_hidden(),
            )
    });
    surface(look)
        .pl(look.space(SPACE_MD))
        .pr(pad_pt(look))
        .gap(look.space(SPACE_MD))
        .child(line)
        .children(retry)
        .children(dismiss)
}

/// Try again or Rejoin: a quiet button on the pill.
fn retry_button(
    retry: Retry,
    account: papo_sdk::AccountId,
    attempt: papo_sdk::CallAttemptId,
    look: &Look,
) -> El {
    row()
        .key(PILL_RETRY_KEY)
        .h(PILL_BUTTON_PT)
        .px(look.space(SPACE_MD))
        .center()
        .radius(button_radius(look))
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
