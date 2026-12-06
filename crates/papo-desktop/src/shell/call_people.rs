//! The shell's side of the people list (`docs/design.md` §17.12): "+n" on the strip of the stage
//! drawn opens it beside itself; its body comes from the call state, in the list's order; a row
//! turns it into that person's menu (in the call you're in) or their profile card (outside it),
//! in its place; and it closes once nobody is left to list, or its "+n" went.
//!
//! The list's look is `call_people`'s; who is there `call::shown`'s.

use papo_sdk::Uuid;
use rune::{El, Tx};

use super::Shell;
use crate::call::Event;
use crate::call::shown::Person;
use crate::call_card::person_menu::{self, CallPerson};
use crate::call_people::{self, CallPeople, people_row_key};
use crate::call_stage::avatar_row::{ROW_MORE_KEY, VIEWER_ROW_MORE_KEY};
use crate::call_stage::strip::STRIP_MORE_KEY;
use crate::call_stage::strip_rest;
use crate::design::{Look, PERSON_MENU_WIDTH_PT};
use crate::menu::{CardView, OpenMenu, Placement};
use crate::timeline::TimelineKey;

impl Shell {
    /// A "+n" keyed `anchor` (the strip's, or the avatar row's on the stage or in the call
    /// viewer): the people list beside it, of the call it shows.
    pub(crate) fn call_more_pressed(&mut self, anchor: String, tx: &mut Tx) {
        let shows = if anchor == VIEWER_ROW_MORE_KEY {
            self.call
                .active()
                .map(|active| (active.account, active.channel))
        } else {
            self.drawn_stage()
                .map(|stage| (stage.key.account, stage.key.channel))
        };
        let Some((account, channel)) = shows else {
            return;
        };
        let list = CallPeople { account, channel };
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
        Some(self.call.listed(list.account, list.channel))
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

    /// The pointer came onto the people list or the card's people (`on`), or left: their order
    /// holds until it leaves, so a row never moves under it.
    pub(crate) fn call_list_hovered(&mut self, on: bool) {
        let order = if on { self.shown_list_order() } else { None };
        self.call_press(Event::OrderHeld(order));
    }

    /// The order of the list of the call's people on screen: the people list's, else the
    /// card's; none while neither shows.
    fn shown_list_order(&self) -> Option<Vec<Uuid>> {
        let users = |people: Vec<Person>| people.iter().map(|person| person.user).collect();
        if let Some(list) = self.nav.menu.as_ref().and_then(|menu| menu.call_people) {
            return Some(users(self.call.listed(list.account, list.channel)));
        }
        if self.call_card_open() {
            return self.call.card().map(|card| users(card.people));
        }
        None
    }

    /// A held order whose list went away without the pointer leaving it (closed by a key, a
    /// press or the call) is let go; returns whether it was.
    pub(super) fn release_unseen_order(&mut self) -> bool {
        if !self.call.order_held() || self.shown_list_order().is_some() {
            return false;
        }
        self.call_press(Event::OrderHeld(None));
        true
    }

    /// The people list, or the menu or card it turned into, closes once the "+n" it grew from
    /// went (everyone fits again, or another layout took its place): it would hang from
    /// nothing. Returns whether it closed.
    pub(super) fn close_without_more(&mut self) -> bool {
        let Some(trigger) = self.nav.menu.as_ref().map(|menu| menu.trigger.as_str()) else {
            return false;
        };
        let folded = |placed: Option<&crate::call_places::Placement>| {
            placed.is_some_and(|placed| placed.more > 0)
        };
        let there = match trigger {
            STRIP_MORE_KEY => self
                .drawn_stage()
                .and_then(|drawn| {
                    let stage = self.call.stage(drawn.key.account, drawn.key.channel);
                    let shrunk = self.is_client_call(drawn.key)
                        && !drawn.here
                        && self.calls.presentation.shrunk();
                    strip_rest(&stage, drawn.here, shrunk, self.calls.stage_widths)
                })
                .is_some(),
            ROW_MORE_KEY => folded(self.calls.places.stage.placed()),
            VIEWER_ROW_MORE_KEY => folded(self.calls.places.viewer.placed()),
            _ => return false,
        };
        if there {
            return false;
        }
        self.close_menu();
        true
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
