//! The shell's side of the call pill and its card (`docs/design.md` §17.3, §17.6): building
//! them from the call state and the names the list knows, the room the header leaves the pill,
//! their presses (the same `call::Event`s and control path as the stage's), a person's menu
//! with their volume, keeping the volumes on this device, and telling the call state the window
//! moved on (which puts away "You left" and an ending seen on its stage).
//!
//! The pill's look and its shedding are `call_pill`'s, the card's `call_card`'s; the call and
//! its rules are `call`'s.

use papo_sdk::{AccountId, CallAttemptId, PlaybackSettings, Uuid};
use rune::{Cx, El, Tx};

use super::Shell;
use crate::call::Event;
use crate::call::pill::Pill;
use crate::call_card::person_menu::{self, CallPerson};
use crate::call_card::{self, ShownCard};
use crate::call_pill::{self, CALL_PILL_KEY, PillRoom, Shed, ShownPill};
use crate::design::{Look, SPACE_LG};
use crate::menu::{CallPersonAction, CardView, OpenMenu, Placement};
use crate::timeline::TimelineKey;

impl Shell {
    /// The window shows `now`: when that is another conversation, the call state hears it
    /// moved on, from the call channel whose stage showed, if one did.
    pub(super) fn call_place_changed(&mut self, now: Option<TimelineKey>) {
        let Some(now) = now else {
            return;
        };
        if self.calls.place.is_some_and(|(place, _)| place == now) {
            return;
        }
        let stage = self
            .shown_call_channel()
            .filter(|key| *key == now)
            .map(|key| (key.account, key.channel));
        let from = self
            .calls
            .place
            .replace((now, stage))
            .and_then(|(_, stage)| stage);
        self.call_press(Event::MovedOn { from });
    }

    /// The call pill, while it shows (not in the call's own channel).
    pub(crate) fn call_pill(&self) -> Option<Pill> {
        let stage = self
            .shown_call_channel()
            .map(|key| (key.account, key.channel));
        self.call.pill(stage)
    }

    /// How much the call pill sheds now, and the names it shows.
    fn pill_shed(&self, pill: &Pill, room: &PillRoom, look: &Look) -> Shed {
        match pill {
            Pill::Call(call) => {
                let (channel, _) = self.call_names(call.account, call.channel);
                call_pill::shed(call, channel, room, &self.calls.slots, look)
            }
            Pill::Ended(_) => Shed::Nothing,
        }
    }

    /// The call pill's element, for the header.
    pub(super) fn call_pill_view(&self, room: &PillRoom, look: &Look) -> Option<El> {
        let pill = self.call_pill()?;
        let (account, channel) = match &pill {
            Pill::Call(call) => (call.account, call.channel),
            Pill::Ended(ending) => (ending.account, ending.channel),
        };
        let (channel, server) = self.call_names(account, channel);
        let shown = ShownPill {
            pill: &pill,
            channel,
            server,
            shed: self.pill_shed(&pill, room, look),
            photos: &self.avatar_photos(),
            card_open: self.call_card_open(),
        };
        Some(call_pill::view(&shown, look))
    }

    /// The call card, over everything while it is open.
    pub(super) fn call_card_view(&self, cx: &Cx<Shell>, look: &Look) -> Option<El> {
        if !self.call_card_open() {
            return None;
        }
        let pill = self.call_pill()?;
        let Pill::Call(call) = &pill else {
            return None;
        };
        let card = self.call.card()?;
        let room = pill_room(cx, look);
        let (channel, server) = self.call_names(call.account, call.channel);
        let shown = ShownCard {
            call,
            card: &card,
            channel,
            server,
            shed: self.pill_shed(&pill, &room, look),
            room: &room,
            photos: &self.avatar_photos(),
            go_to: self.call_reachable(call.account),
        };
        call_card::view(&shown, look)
    }

    /// Whether the card is open on the call under way.
    pub(super) fn call_card_open(&self) -> bool {
        self.calls.card.is_some() && self.calls.card == self.call.active().map(|a| a.attempt)
    }

    /// The names of `account`'s call channel `channel` and its server, as the list says them;
    /// empty for one no longer listed.
    fn call_names(&self, account: AccountId, channel: Uuid) -> (&str, &str) {
        let Some(server) = self.nav.servers().get(account.server()) else {
            return ("", "");
        };
        let id = channel.to_string();
        let channel = server
            .channels
            .iter()
            .find(|entry| entry.id == id)
            .map_or("", |entry| entry.name.as_str());
        (channel, server.name.as_str())
    }

    /// Whether `account`'s channels are the ones its server shows, so its call's channel is
    /// one press away.
    fn call_reachable(&self, account: AccountId) -> bool {
        self.nav
            .servers()
            .get(account.server())
            .and_then(|server| server.account.as_ref())
            .is_some_and(|shown| shown.id == account)
    }

    /// The pill's body, or the collapsed pill: the card opens, or folds.
    pub(crate) fn call_pill_body_pressed(&mut self, tx: &mut Tx) {
        if self.call_card_open() {
            self.close_call_card();
            tx.focus(CALL_PILL_KEY, false);
            return;
        }
        let Some(attempt) = self.call.active().map(|active| active.attempt) else {
            return;
        };
        self.worked_outside();
        self.calls.card = Some(attempt);
        self.hold_talkers();
        tx.focus(call_card::CALL_CARD_KEY, true);
    }

    /// Escape or a press outside folds the card.
    pub(crate) fn close_call_card(&mut self) {
        self.calls.card = None;
        self.hold_talkers();
    }

    /// The pointer came onto the pill, or left it.
    pub(crate) fn call_pill_hovered(&mut self, on: bool) {
        self.calls.pill_hovered = on;
        self.hold_talkers();
    }

    /// Who the pill shows as talking holds while the pointer is on it or its card is open.
    fn hold_talkers(&mut self) {
        let held = self.calls.pill_hovered || self.calls.card.is_some();
        self.call_press(Event::TalkersHeld(held));
    }

    /// Leave on the pill or the card: the call they showed.
    pub(crate) fn call_pill_leave_pressed(&mut self, account: AccountId, channel: Uuid) {
        self.close_call_card();
        self.call_press(Event::LeavePressed { account, channel });
    }

    /// Try again or Rejoin on an ending's pill.
    pub(crate) fn call_retry_pressed(&mut self, account: AccountId, attempt: CallAttemptId) {
        self.call_press(Event::RetryPressed { account, attempt });
    }

    /// ✕ on an ending's pill.
    pub(crate) fn call_ending_dismissed(&mut self, account: AccountId, attempt: CallAttemptId) {
        self.call_press(Event::EndingDismissed { account, attempt });
    }

    /// The card's way back: the call's channel opens.
    pub(crate) fn call_card_go_pressed(&mut self, tx: &mut Tx) {
        let Some((account, channel)) = self.call.active().map(|a| (a.account, a.channel)) else {
            return;
        };
        if !self.call_reachable(account) {
            return;
        }
        self.close_call_card();
        self.worked_outside();
        self.awaited_dm = None;
        self.nav.select_server(account.server());
        self.nav.select_channel(&channel.to_string());
        self.sync_timeline(Some(tx));
    }

    /// A person's row on the card: their menu beside it.
    pub(crate) fn call_card_person_pressed(&mut self, user: Uuid, row_key: String, tx: &mut Tx) {
        let Some(active) = self.call.active() else {
            return;
        };
        let mut menu = OpenMenu::with_entries(
            Placement::Beside(row_key.clone()),
            row_key,
            Vec::new(),
            crate::design::PERSON_MENU_WIDTH_PT,
        );
        menu.call_person = Some(CallPerson {
            account: active.account,
            channel: active.channel,
            user,
        });
        self.nav.menu = Some(menu);
        tx.focus(person_menu::VOLUME_KEY, true);
    }

    /// The open person's menu's body; none once they left the call (the menu then closes).
    pub(super) fn call_person_body(&self, look: &Look) -> Option<El> {
        let person = self.nav.menu.as_ref()?.call_person?;
        let active = self.call.active()?;
        if active.account != person.account || active.channel != person.channel {
            return None;
        }
        let participant = active
            .participants
            .iter()
            .find(|participant| participant.user == person.user)?;
        let name = participant
            .nickname
            .as_deref()
            .or(participant.username.as_deref())
            .unwrap_or(crate::strings::someone());
        Some(person_menu::body(
            person,
            name,
            self.call.volume(person.user),
            &self.avatar_photos(),
            look,
        ))
    }

    /// A person's volume moved to `percent`: heard at once, kept once `done`.
    pub(crate) fn call_volume_set(&mut self, user: Uuid, percent: u16, done: bool, tx: &mut Tx) {
        let muted = self.call.volume(user).muted;
        self.set_call_volume(user, PlaybackSettings::new(percent, muted), done, tx);
    }

    /// What a person's menu picked about `user`.
    pub(super) fn call_person_action(&mut self, user: Uuid, action: CallPersonAction, tx: &mut Tx) {
        match action {
            CallPersonAction::MuteForMe => {
                let volume = self.call.volume(user);
                let muted = PlaybackSettings::new(volume.gain_percent, !volume.muted);
                self.set_call_volume(user, muted, true, tx);
            }
            CallPersonAction::ViewProfile => {
                let Some(menu) = self.nav.menu.as_mut() else {
                    return;
                };
                let Some(person) = menu.call_person.take() else {
                    return;
                };
                let key = TimelineKey {
                    account: person.account,
                    channel: person.channel,
                };
                menu.card = Some(CardView {
                    key,
                    user,
                    banning: false,
                });
                tx.focus(super::profile_card::first_key(key, user), true);
                self.load_profile(key, user);
            }
        }
    }

    fn set_call_volume(&mut self, user: Uuid, playback: PlaybackSettings, done: bool, tx: &mut Tx) {
        self.call_press(Event::VolumeSet { user, playback });
        if done && let Some(write) = self.calls.volumes.save(self.call.volumes()) {
            self.write_call_volumes(write, tx);
        }
    }

    /// Writes the call volumes, and whatever change waited for them.
    pub(crate) fn write_call_volumes(&mut self, write: crate::device_settings::Write, tx: &mut Tx) {
        self.run_write(
            write,
            |shell, ok, tx| {
                if let Some(next) = shell.calls.volumes.written(ok) {
                    shell.write_call_volumes(next, tx);
                }
            },
            tx,
        );
    }

    /// The pill's name slot showing `slot` was laid out `width_pt` wide.
    pub(crate) fn call_slot_measured(&mut self, slot: &str, width_pt: f32) {
        let slots = &mut self.calls.slots;
        if slots.get(slot) == Some(&width_pt) {
            return;
        }
        // A handful of texts at most (the call's name, Connecting, Reconnecting); a long run
        // of calls doesn't keep them all.
        if slots.len() > 8 {
            slots.clear();
        }
        slots.insert(slot.to_owned(), width_pt);
    }
}

/// The room the header leaves the pill, as last laid out.
pub(super) fn pill_room(cx: &Cx<Shell>, look: &Look) -> PillRoom {
    // The title's own parts, never squeezed, and the title pill's padding around them: the
    // title pill itself shrinks for the pill (and stretches with its description).
    let own = cx.layout_with(super::title::TITLE_OWN_KEY, |rect| rect[2]);
    PillRoom {
        header: cx.layout(super::header::HEADER_PILLS_KEY),
        title_pt: own.map(|own| own + 2.0 * look.space(SPACE_LG)),
        actions_pt: cx.layout_with(super::header::ACTIONS_PILL_KEY, |rect| rect[2]),
        pill: cx.layout(CALL_PILL_KEY),
    }
}
