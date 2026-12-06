//! The shell's side of the people list (`docs/design.md` §17.12): "+n" on the strip of the stage
//! drawn opens it beside itself; its body comes from the call state, in the list's order; a row
//! turns it into that person's menu (in the call you're in) or their profile card (outside it),
//! in its place; and it closes once nobody is left to list.
//!
//! The list's look is `call_people`'s; who is there `call::shown`'s.

use papo_sdk::Uuid;
use rune::{El, Tx};

use super::Shell;
use crate::call::shown::{Person, listed};
use crate::call_card::person_menu::{self, CallPerson};
use crate::call_people::{self, CallPeople, people_row_key};
use crate::design::{Look, PERSON_MENU_WIDTH_PT};
use crate::menu::{CardView, OpenMenu, Placement};
use crate::timeline::TimelineKey;

impl Shell {
    /// "+n" on the strip of the stage drawn, keyed `anchor`: the people list beside it.
    pub(crate) fn call_strip_more_pressed(&mut self, anchor: String, tx: &mut Tx) {
        let Some(stage) = self.drawn_stage() else {
            return;
        };
        let list = CallPeople {
            account: stage.key.account,
            channel: stage.key.channel,
        };
        let mut menu = OpenMenu::with_entries(
            Placement::Beside(anchor.clone()),
            anchor,
            Vec::new(),
            PERSON_MENU_WIDTH_PT,
        );
        menu.call_people = Some(list);
        self.nav.menu = Some(menu);
        // The keyboard lands on the first row it can press: yours is only read.
        let first = self
            .call_people_listed()
            .and_then(|people| people.into_iter().find(|person| !person.you));
        if let Some(person) = first {
            tx.focus(people_row_key(person.user), true);
        }
    }

    /// The open people list's rows, in its order; none while it isn't open.
    pub(super) fn call_people_listed(&self) -> Option<Vec<Person>> {
        let list = self.nav.menu.as_ref()?.call_people?;
        Some(listed(self.call.people(list.account, list.channel)))
    }

    /// The open people list's body; none once nobody is left in the call (it then closes).
    pub(super) fn call_people_body(&self, look: &Look) -> Option<El> {
        let list = self.nav.menu.as_ref()?.call_people?;
        let people = self
            .call_people_listed()
            .filter(|people| !people.is_empty())?;
        Some(call_people::body(
            list,
            &people,
            &self.avatar_photos(),
            look,
        ))
    }

    /// A row of the list showing `list`: it turns into `user`'s menu in the call you're in, or
    /// their profile card outside it, where the list was.
    pub(crate) fn call_people_row_pressed(&mut self, list: CallPeople, user: Uuid, tx: &mut Tx) {
        let in_call = self
            .call
            .active()
            .is_some_and(|active| active.account == list.account && active.channel == list.channel);
        let Some(menu) = self.nav.menu.as_mut() else {
            return;
        };
        menu.call_people = None;
        if in_call {
            menu.call_person = Some(CallPerson {
                account: list.account,
                channel: list.channel,
                user,
                from_screen: false,
            });
            tx.focus(person_menu::VOLUME_KEY, true);
            return;
        }
        let key = TimelineKey {
            account: list.account,
            channel: list.channel,
        };
        menu.card = Some(CardView {
            key,
            user,
            banning: false,
        });
        tx.focus(super::profile_card::first_key(key, user), true);
        self.load_profile(key, user);
    }

    /// The people list closes once nobody is left in it (the call ended, or everyone left).
    pub(super) fn close_empty_people_list(&mut self) {
        if self
            .call_people_listed()
            .is_some_and(|people| people.is_empty())
        {
            self.close_menu();
        }
    }
}
