//! A control's own tooltip (`docs/design.md` §10 and §13: every icon-only button with its
//! shortcut, the hover bar's actions, a reaction chip's who reacted): its words, then its keys as
//! keycaps, in `type-caption` on a `radius-card` pill under the control, once the pointer has
//! rested on it for 0.5 s; one at a time in the window.
//!
//! Rune's `El::help` draws every tooltip of a window in one look, which stays the one for a
//! link's address and the edited time, set in the text in mono (`shell/view.rs`). A control's
//! tooltip is drawn here instead: Rune's headless delay machine (`rune_headless::TooltipState`)
//! says when it shows, and Rune's floating placement hangs it from the control's key. As Rune's
//! did, it never opens on keyboard focus and takes no input; it goes when the pointer leaves the
//! control, on a press anywhere, a key, or a wheel over the control, and with the control.
//!
//! Owns the tooltip's state and its surface. A control asks for one with [`Tooltipped`]; its
//! host hears the pointer and the dismissals ([`TooltipHost`]), and words a late tooltip
//! ([`Words::Reactors`]).

use papo_sdk::Uuid;
use papo_sdk_ui::operations::ReactionEmoji;
use rune::{El, Transition, Tx, el, row, text};
use rune_headless::{FloatingPlacement, Placement, TooltipEffect, TooltipEvent, TooltipState};

use crate::design::{
    HINT_DELAY_S, HINT_GAP_PT, HINT_MAX_WIDTH_PT, HINT_PAD_PT, Look, PILL_OUTLINE_PT, RADIUS_CARD,
    TYPE_CAPTION, TYPE_CAPTION_MEDIUM,
};
use crate::timeline::TimelineKey;

/// The tooltip's element key.
pub(crate) const TOOLTIP_KEY: &str = "tooltip";

/// A keycap: its height, its padding either side, its corner radius, the room between two, and
/// between the words and the first, in points; its fill's and its label's share of the
/// tooltip's ink. As Rune's keycaps were.
const KEYCAP_HEIGHT_PT: f32 = 16.0;
const KEYCAP_PAD_PT: f32 = 4.0;
const KEYCAP_RADIUS_PT: f32 = 3.0;
const KEYCAP_GAP_PT: f32 = 2.0;
const KEYCAP_LEAD_PT: f32 = 6.0;
const KEYCAP_FILL_ALPHA: f32 = 0.08;
const KEYCAP_INK_ALPHA: f32 = 0.7;

/// What a tooltip says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Words {
    /// Words known when the pointer arrives.
    Said(String),
    /// Who reacted with `emoji` to message `id` in `key`'s timeline: read once the pointer rests
    /// on the chip, so its host words it each time it is drawn.
    Reactors {
        key: TimelineKey,
        id: Uuid,
        emoji: ReactionEmoji,
    },
}

/// A control's tooltip.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tip {
    /// The control's key, unique in the window: the tooltip hangs from it.
    pub(crate) anchor: String,
    pub(crate) words: Words,
    /// Keycaps after the words: the control's shortcut.
    pub(crate) keys: Vec<String>,
}

impl Tip {
    /// The tooltip `words`, then `keys`, of the control keyed `anchor`.
    pub(crate) fn said(anchor: impl Into<String>, words: impl Into<String>, keys: &[&str]) -> Tip {
        Tip {
            anchor: anchor.into(),
            words: Words::Said(words.into()),
            keys: keys.iter().map(|&key| key.to_owned()).collect(),
        }
    }
}

/// The window's tooltip: the control the pointer rests on, and when its tooltip shows.
#[derive(Debug)]
pub(crate) struct Tooltips {
    state: TooltipState,
    /// The control the pointer is on, if it has a tooltip.
    tip: Option<Tip>,
    /// It went on a dismissal that may commit no view (a key nothing took): the next tick
    /// says so.
    gone_undrawn: bool,
}

impl Default for Tooltips {
    fn default() -> Self {
        Tooltips {
            // As Rune's `El::help` in Papo's window: after the hint's delay, with no warm skip,
            // never on keyboard focus, not hoverable itself, and gone on a press.
            state: TooltipState::tooltip()
                .open_delay(HINT_DELAY_S)
                .skip_delay(0.0)
                .open_on_focus(false)
                .interactive(false)
                .dismiss_on_press(true),
            tip: None,
            gone_undrawn: false,
        }
    }
}

/// What a change to the tooltip came to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Change {
    /// Whether it showed or went.
    pub(crate) shown_or_gone: bool,
    /// When, on the window's clock, to tick it, in seconds.
    pub(crate) wake_s: Option<f64>,
}

impl Tooltips {
    /// The pointer came onto (`hovered`) or left the control `tip` belongs to, at `now_s`.
    /// Another control's tooltip goes, and this one waits its own delay.
    pub(crate) fn hovered(&mut self, tip: Tip, hovered: bool, now_s: f64) -> Change {
        let was_open = self.state.is_open();
        let same = self
            .tip
            .as_ref()
            .is_some_and(|current| current.anchor == tip.anchor);
        let wake_s = if hovered {
            if !same {
                self.state.reset();
            }
            self.tip = Some(tip);
            wake(self.state.step(TooltipEvent::TriggerEnter { now: now_s }))
        } else if same {
            self.state.step(TooltipEvent::TriggerLeave { now: now_s });
            self.tip = None;
            None
        } else {
            // Leaving one control after coming onto the next: the next one's stays.
            None
        };
        Change {
            shown_or_gone: was_open != self.state.is_open(),
            wake_s,
        }
    }

    /// A press, a key or a wheel: the tooltip goes, or never shows, until the pointer comes
    /// onto a control again. Returns whether it was showing.
    pub(crate) fn dismissed(&mut self, now_s: f64) -> bool {
        if self.tip.is_none() {
            return false;
        }
        let was_open = self.state.is_open();
        self.state.step(TooltipEvent::Press { now: now_s });
        self.gone_undrawn |= was_open;
        was_open
    }

    /// The clock reached `now_s`: a waiting tooltip shows. Returns whether it showed, or went
    /// since the last tick without the view being drawn.
    pub(crate) fn tick(&mut self, now_s: f64) -> bool {
        let was_open = self.state.is_open();
        self.state.step(TooltipEvent::Tick { now: now_s });
        let gone_undrawn = std::mem::take(&mut self.gone_undrawn);
        was_open != self.state.is_open() || gone_undrawn
    }

    /// The tooltip showing, if one is.
    pub(crate) fn shown(&self) -> Option<&Tip> {
        self.tip.as_ref().filter(|_| self.state.is_open())
    }
}

/// When the delay machine asks to be ticked, if it does.
fn wake(effects: rune::machine::Effects<TooltipEffect>) -> Option<f64> {
    effects.into_iter().find_map(|effect| match effect {
        TooltipEffect::WakeAt(at_s) => Some(at_s),
        TooltipEffect::Opened | TooltipEffect::Closed => None,
    })
}

/// What hears a control's tooltip: the pointer on the control, and what dismisses it. Each
/// returns whether the tooltip showed or went; neither marks `tx` live-only, since the change
/// can share it with another (a key's edit, a hover's own).
pub(crate) trait TooltipHost: 'static {
    /// The pointer came onto (`hovered`) or left the control `tip` belongs to.
    fn tooltip_hovered(&mut self, tip: Tip, hovered: bool, tx: &mut Tx) -> bool;
    /// A press, a key or a wheel came.
    fn tooltip_dismissed(&mut self, tx: &mut Tx) -> bool;
}

/// A control with a tooltip.
pub(crate) trait Tooltipped {
    /// Keys this control `anchor`, unique in the window, and gives it the tooltip `words`, then
    /// `keys` as keycaps. Its name already says the words, so assistive technology hears
    /// nothing more, as with Rune's `El::help`.
    fn tooltip<S: TooltipHost>(
        self,
        anchor: impl Into<String>,
        words: impl Into<String>,
        keys: &[&str],
    ) -> El;

    /// As [`Tooltipped::tooltip`], for a control whose name doesn't say the words: they
    /// describe it.
    fn described_tooltip<S: TooltipHost>(
        self,
        anchor: impl Into<String>,
        words: impl Into<String>,
        keys: &[&str],
    ) -> El;

    /// Keys this control `tip.anchor` and gives it `tip`.
    fn tooltip_of<S: TooltipHost>(self, tip: Tip) -> El;
}

impl Tooltipped for El {
    fn tooltip<S: TooltipHost>(
        self,
        anchor: impl Into<String>,
        words: impl Into<String>,
        keys: &[&str],
    ) -> El {
        self.tooltip_of::<S>(Tip::said(anchor, words, keys))
    }

    fn described_tooltip<S: TooltipHost>(
        self,
        anchor: impl Into<String>,
        words: impl Into<String>,
        keys: &[&str],
    ) -> El {
        let words = words.into();
        self.description(words.clone())
            .tooltip_of::<S>(Tip::said(anchor, words, keys))
    }

    fn tooltip_of<S: TooltipHost>(self, tip: Tip) -> El {
        let anchor = tip.anchor.clone();
        self.key(anchor)
            .on_hover_change(move |host: &mut S, hovered, tx| {
                if !host.tooltip_hovered(tip.clone(), hovered, tx) {
                    tx.live_only();
                }
            })
            // A wheel over the control scrolls on, and the tooltip goes.
            .on_wheel(|host: &mut S, _wheel, tx| {
                host.tooltip_dismissed(tx);
                false
            })
    }
}

/// The tooltip `tip` saying `words`, under its control (over it where there's no room), as
/// wide as its words up to the hint's widest. It shows and goes at once, as Rune's did.
pub(crate) fn view(tip: &Tip, words: &str, look: &Look) -> El {
    let ink = look.palette.text_secondary;
    let keycaps = tip.keys.iter().map(|key| {
        el().h(KEYCAP_HEIGHT_PT)
            .px(KEYCAP_PAD_PT)
            .radius(KEYCAP_RADIUS_PT)
            .center()
            .fill(ink.alpha(KEYCAP_FILL_ALPHA))
            .child(
                text(key.as_str())
                    .font(look.font(TYPE_CAPTION_MEDIUM))
                    .color(ink.alpha(KEYCAP_INK_ALPHA)),
            )
    });
    let keys = row()
        .gap(KEYCAP_GAP_PT)
        .center_y()
        .ml(KEYCAP_LEAD_PT)
        .children(keycaps);
    let (vertical, horizontal) = HINT_PAD_PT;
    let surface = row()
        .key(TOOLTIP_KEY)
        .max_w(HINT_MAX_WIDTH_PT)
        .px(horizontal)
        .py(vertical)
        .center_y()
        .radius(look.radius(RADIUS_CARD))
        .fill(look.palette.surface_pill)
        .border(PILL_OUTLINE_PT, look.palette.line_pill)
        .role("tooltip")
        .label(words)
        .transition(Transition::none())
        .child(text(words).font(look.font(TYPE_CAPTION)).color(ink))
        .children((!tip.keys.is_empty()).then_some(keys));
    FloatingPlacement::new(Placement::Bottom)
        .gap(HINT_GAP_PT)
        .apply(surface, &tip.anchor)
}

#[cfg(test)]
mod tests;
