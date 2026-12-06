//! What the window draws of the client's call (`docs/design.md` §17): the pill, the card while
//! open, the stage of the channel shown (and the call's own while it shows elsewhere), the people under the call's channel, the rings in the
//! rooms the list shows and the rail's disc, so a post the window doesn't show redraws nothing:
//! a speaker change nobody draws, who talks while the pill above the account shows (it shows
//! nobody talking), a round trip while neither that pill nor the card shows it. And closing a
//! person's menu once they left the call.
//!
//! Owns only that comparison; what each part shows is `call`'s.

use super::Shell;
use crate::call::pill::{CallCard, Pill};
use crate::call::shown::{Person, Stage};

impl Shell {
    /// Everything drawn from the client's call: the pill, the card while open, the stage of
    /// the channel shown, the call's own while it shows elsewhere (here, picture in picture, the
    /// viewer), the people under the call's channel when the list shows its server,
    /// and the rail's disc.
    pub(super) fn call_drawn(&self) -> CallDrawn {
        let shown = self.shown_account();
        let list = self
            .call
            .active()
            .filter(|active| Some(active.account) == shown)
            .map(|active| self.call.people(active.account, active.channel));
        let place = self.shown_pill_place();
        CallDrawn {
            pill: self.call_pill().map(|pill| match place {
                // The pill above the account shows nobody talking.
                Some(super::call_pill::CardFrom::Account) => pill.without_talkers(),
                _ => pill,
            }),
            card: self.call_card_open().then(|| self.call.card()).flatten(),
            stage: self
                .shown_call_channel()
                .map(|key| self.call.stage(key.account, key.channel)),
            elsewhere: self.call_shown_elsewhere(),
            list,
            server: self.call.call_server(),
            rooms: shown
                .map(|account| self.call.room_rings(account))
                .unwrap_or_default(),
            // Only the pill above the account says the round trip; the card's own is the
            // card's.
            round_trip_ms: (place == Some(super::call_pill::CardFrom::Account))
                .then(|| self.call.active().and_then(|active| active.round_trip_ms))
                .flatten(),
            people_list: self.call_people_listed(),
            menu_volume: self
                .nav
                .menu
                .as_ref()
                .and_then(|menu| menu.call_person)
                .and_then(|person| self.call_person_volumes(person.user)),
        }
    }

    /// A person's menu whose person is no longer in the call closes.
    pub(super) fn close_gone_person_menu(&mut self) {
        let Some(person) = self.nav.menu.as_ref().and_then(|menu| menu.call_person) else {
            return;
        };
        let there = self.call.active().is_some_and(|active| {
            active.account == person.account
                && active.channel == person.channel
                && active
                    .participants
                    .iter()
                    .any(|participant| participant.user == person.user)
        });
        if !there {
            self.close_menu();
        }
    }
}

/// What is drawn of the client's call, to tell a post that changes the window from one that
/// doesn't.
#[derive(PartialEq)]
pub(super) struct CallDrawn {
    pill: Option<Pill>,
    card: Option<CallCard>,
    stage: Option<Stage>,
    /// The client's call's stage while it shows outside its channel: brought here, as picture
    /// in picture, or in the call viewer.
    elsewhere: Option<Stage>,
    list: Option<Vec<Person>>,
    server: Option<papo_sdk::ServerId>,
    rooms: Vec<(papo_sdk::Uuid, Vec<papo_sdk::Uuid>)>,
    round_trip_ms: Option<u32>,
    /// The people list's rows, while it is open.
    people_list: Option<Vec<Person>>,
    menu_volume: Option<crate::call_card::person_menu::Volumes>,
}
