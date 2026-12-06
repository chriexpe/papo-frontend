//! A message's hover bar from the shell's side (`docs/design.md` §10): its presses. Add
//! reaction (or + on a focused message, or Add reaction after the reactions) opens the Emoji
//! picker for a reaction, grown from the button (`emoji_picker`).

use papo_sdk::Uuid;
use rune::Tx;

use super::Shell;
use crate::menu::Placement;
use crate::timeline::TimelineKey;
use crate::timeline::hover_bar::{BarPress, more_key};

impl Shell {
    /// A press on message `id`'s bar, or on Add reaction after its reactions.
    pub(super) fn bar_press(&mut self, key: TimelineKey, id: Uuid, press: BarPress, tx: &mut Tx) {
        match press {
            BarPress::React { emoji } => {
                self.toggle_reaction(key, id, &emoji);
            }
            BarPress::AddReaction(from) => self.reaction_picker(key, id, from, tx),
            BarPress::Reply => {
                self.reply_to(key, id, tx);
            }
            BarPress::Edit => {
                self.edit(key, id, tx);
            }
            BarPress::More => {
                let trigger = pointer_trigger(tx);
                self.open_message_menu(key, id, Placement::BelowEnd(more_key(id)), trigger);
            }
        }
    }

    /// The bar's top three, 1 2 3 on the focused message: reacts with the
    /// `index`th quick reaction, or takes yours back.
    pub(super) fn quick_react(&mut self, key: TimelineKey, id: Uuid, index: usize) -> bool {
        let Some(emoji) = self.quick_reactions(key.account).get(index).cloned() else {
            return false;
        };
        self.toggle_reaction(key, id, &emoji)
    }
}

/// What gets the keyboard back from a menu the pointer opened: what had
/// it, else the composer.
pub(super) fn pointer_trigger(tx: &Tx) -> String {
    tx.focused()
        .map_or_else(|| crate::composer::COMPOSER_KEY.to_owned(), str::to_owned)
}
