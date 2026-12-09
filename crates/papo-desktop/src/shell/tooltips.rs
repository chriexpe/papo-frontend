//! The shell's side of a control's tooltip (`tooltip`): the pointer on a control, a press, a
//! key or a wheel dismissing it, its delay's tick, and its words, a reaction chip's read late.
//!
//! The window's capture hears every key (`call_keys::hear_call_keys`) and the shell's root
//! every press (`view`); both dismiss.

use std::time::Duration;

use papo_sdk_ui::reaction_chips;
use rune::{Cx, El, Tx};

use super::Shell;
use crate::design::Look;
use crate::tooltip::{self, Tip, TooltipHost, Words};

impl TooltipHost for Shell {
    fn tooltip_hovered(&mut self, tip: Tip, hovered: bool, tx: &mut Tx) -> bool {
        // Resting on a reaction chip reads who reacted, for its tooltip.
        if hovered && let Words::Reactors { key, id, .. } = &tip.words {
            crate::timeline::TimelineHost::chip_hovered(self, *key, *id);
        }
        let now_s = tx.clock();
        let change = self.tooltips.hovered(tip, hovered, now_s);
        if let Some(wake_s) = change.wake_s {
            tx.wake_after(Duration::from_secs_f64((wake_s - now_s).max(0.0)));
        }
        change.shown_or_gone
    }

    fn tooltip_dismissed(&mut self, tx: &mut Tx) -> bool {
        let gone = self.tooltips.dismissed(tx.clock());
        if gone {
            // A key nothing takes commits no view: the next poll draws it gone.
            tx.wake_after(Duration::ZERO);
        }
        gone
    }
}

impl Shell {
    /// A waiting tooltip shows once its delay is over. Returns whether it did.
    pub(super) fn poll_tooltip(&mut self, clock_s: f64) -> bool {
        self.tooltips.tick(clock_s)
    }

    /// The tooltip showing, over everything, while its control is drawn and it has words.
    pub(super) fn tooltip_view(&self, look: &Look, cx: &Cx<Shell>) -> Option<El> {
        let tip = self.tooltips.shown()?;
        cx.layout_size(&tip.anchor)?;
        let words = self.tooltip_words(&tip.words)?;
        Some(tooltip::view(tip, &words, look))
    }

    /// What `words` say now: none for a chip whose reactors are still being read.
    fn tooltip_words(&self, words: &Words) -> Option<String> {
        match words {
            Words::Said(words) => Some(words.clone()).filter(|words| !words.is_empty()),
            Words::Reactors { key, id, emoji } => {
                let open = self.shown_timeline(*key)?;
                let (message, _) = open.message(*id)?;
                let chips = reaction_chips(message, &self.outgoing(key.account));
                let chip = chips.iter().find(|chip| chip.emoji == *emoji)?;
                let list = open
                    .reactors
                    .get(*id, &chips)
                    .filter(|list| list.started())?;
                let name = self
                    .reacting()
                    .shown(emoji)?
                    .drawn(key.account, &self.emoji_looks())
                    .name;
                Some(crate::timeline::reaction_who(open, list, chip, &name))
            }
        }
    }
}
