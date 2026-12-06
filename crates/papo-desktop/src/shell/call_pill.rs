//! The shell's side of the call pills and their card (`docs/design.md` §17.3): building them
//! from the call state and the names the list knows, the room the header leaves the floating
//! pill, their presses (the same `call::Event`s and control path as the stage's), which pill
//! opened the card and that it never outlives its call, holding who talks under the pointer,
//! and telling the call state the window moved on (which puts away "You left" and an ending
//! seen on its stage). Settings › Voice and video › Call controls picks the pill: floating in
//! the header, or above the account while the sidebar docks; folded, the controls float
//! whatever the setting says (§17.3), and an open card moves to the pill that shows.
//!
//! The pills' look and shedding are `call_pill`'s, the card's `call_card`'s, a person's menu
//! `shell/call_person.rs`'s; the call and its rules are `call`'s.

use papo_sdk::{AccountId, CallAttemptId, Uuid};
use rune::{Cx, El, Tx};

use super::Shell;
use crate::call::Event;
use crate::call::pill::Pill;
use crate::call_card::{self, CARD_PREFIX, CardPlace, ShownCard};
use crate::call_pill::account::{self, ACCOUNT_CALL_KEY, ShownAccountPill};
use crate::call_pill::{self, CALL_PILL_KEY, PILL_PREFIX, PillRoom, Shed, ShownPill};
use crate::design::{Look, SPACE_LG};
use crate::settings::rows::device_name;
use crate::sidebar::Shown;
use crate::timeline::TimelineKey;
use crate::voice_settings::CallControls;
use papo_sdk::AudioDeviceKind;

/// Which pill the card grew from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CardFrom {
    /// The floating pill in the header.
    Header,
    /// The pill above the account.
    Account,
}

/// The open card: the attempt it shows and the pill it grew from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OpenCard {
    pub(crate) attempt: CallAttemptId,
    pub(crate) from: CardFrom,
}

impl Shell {
    /// The window shows `now`: when that is another conversation, the call state hears it
    /// moved on, from the call channel whose stage showed, if one did.
    pub(super) fn call_place_changed(&mut self, now: Option<TimelineKey>, tx: Option<&mut Tx>) {
        if self.calls.place.0 == now {
            return;
        }
        let stage = self
            .shown_call_channel()
            .filter(|key| Some(*key) == now)
            .map(|key| (key.account, key.channel));
        let (_, from) = std::mem::replace(&mut self.calls.place, (now, stage));
        self.left_call_stage(from);
        self.call_press(Event::MovedOn { from });
        // The stage came or went: its videos are received, or no longer.
        self.follow_call_videos();
        self.card_follows_pill();
        // The pill may show here what the stage didn't: who spoke lately, to wait out.
        if let Some(tx) = tx {
            self.schedule_call_wake(tx);
        }
    }

    /// The call pill, while it shows (not in the call's own channel). "You left" a channel no
    /// longer listed says nothing: there is nothing to rejoin, nor a name to say.
    pub(crate) fn call_pill(&self) -> Option<Pill> {
        let stage = self
            .shown_call_channel()
            .map(|key| (key.account, key.channel));
        let pill = self.call.pill(stage).filter(|pill| match pill {
            Pill::Ended(ending) if ending.ending == crate::call::Ending::Left => {
                !self.call_names(ending.account, ending.channel).0.is_empty()
            }
            _ => true,
        });
        match pill {
            Some(Pill::Call(mut call)) => {
                call.elsewhere = self.calls.presentation.elsewhere();
                call.stage_layout = self
                    .calls
                    .layouts
                    .get(crate::call_layouts::LayoutSurface::Stage);
                Some(Pill::Call(call))
            }
            other => other,
        }
    }

    /// Where the call's controls show now (§17.3): as Voice and video's Call controls places
    /// them, but above your account only while the sidebar docks; folded, by the window's
    /// width or by choice, they float whatever the setting says. The one place every pill,
    /// the card and the floating video read it from; the setting itself stays as saved.
    pub(super) fn call_controls_place(&self) -> CallControls {
        match self.voice_settings().controls {
            CallControls::AboveAccount if self.sidebar_shown() == Shown::Docked => {
                CallControls::AboveAccount
            }
            CallControls::AboveAccount | CallControls::Floating => CallControls::Floating,
        }
    }

    /// Where the pill shows the call (`call_controls_place`); none while no pill shows.
    pub(super) fn shown_pill_place(&self) -> Option<CardFrom> {
        self.call_pill()?;
        Some(card_from(self.call_controls_place()))
    }

    /// The floating pill, while the call's controls float.
    pub(super) fn floating_pill(&self) -> Option<Pill> {
        self.call_pill()
            .filter(|_| self.call_controls_place() == CallControls::Floating)
    }

    /// The sidebar docked or folded, so the call's controls may have moved: an open card moves
    /// to the pill that shows them, and who talks holds, and wakes, as that pill needs (only
    /// the floating one shows who talked lately).
    pub(super) fn call_place_moved(&mut self, tx: &mut Tx) {
        let from = card_from(self.call_controls_place());
        if let Some(card) = &mut self.calls.card {
            card.from = from;
        }
        self.hold_talkers();
        self.schedule_call_wake(tx);
    }

    /// The floating pill's element, for the header.
    pub(super) fn call_pill_view(&self, room: &PillRoom, look: &Look) -> Option<El> {
        let pill = self.floating_pill()?;
        let (channel, server) = self.pill_names(&pill);
        let shown = ShownPill {
            pill: &pill,
            channel,
            server,
            shed: self.pill_shed(&pill, room, look),
            photos: &self.avatar_photos(),
            card_open: self.card_from() == Some(CardFrom::Header),
        };
        Some(call_pill::view(&shown, look))
    }

    /// The pill above the account, for the pane beside the rail.
    pub(crate) fn call_account_view(&self, look: &Look) -> Option<El> {
        let pill = self
            .call_pill()
            .filter(|_| self.call_controls_place() == CallControls::AboveAccount)?;
        let shown = self.shown_account_pill(&pill);
        Some(account::view(&shown, look))
    }

    fn shown_account_pill<'a>(&'a self, pill: &'a Pill) -> ShownAccountPill<'a> {
        let (channel, server) = self.pill_names(pill);
        ShownAccountPill {
            pill,
            channel,
            server,
            round_trip_ms: self.call.active().and_then(|active| active.round_trip_ms),
            card_open: self.card_from() == Some(CardFrom::Account),
        }
    }

    /// The call card, over everything while it is open.
    pub(super) fn call_card_view(&self, cx: &Cx<Shell>, look: &Look) -> Option<El> {
        let from = self.card_from()?;
        let pill = self.call_pill()?;
        let Pill::Call(call) = &pill else {
            return None;
        };
        let card = self.call.card()?;
        let place = match from {
            CardFrom::Header => {
                let mut room = pill_room(self, cx, look);
                room.pill = cx.layout(CALL_PILL_KEY);
                CardPlace::Header {
                    shed: self.pill_shed(&pill, &room, look),
                    room,
                }
            }
            CardFrom::Account => CardPlace::Account {
                pill: cx.layout(ACCOUNT_CALL_KEY)?,
                window_h: cx.layout_size(super::view::ROOT_KEY)?[1],
                rows: Box::new(account::rows(
                    &self.shown_account_pill(&pill),
                    CARD_PREFIX,
                    look,
                )),
            },
        };
        let (channel, server) = self.pill_names(&pill);
        call_card::view(
            ShownCard {
                call,
                card: &card,
                channel,
                server,
                place,
                photos: &self.avatar_photos(),
                microphone: device_name(self.chosen_device(AudioDeviceKind::Microphone)),
                speaker: device_name(self.chosen_device(AudioDeviceKind::Speaker)),
                camera: device_name(self.voice_settings().camera.as_ref()),
            },
            look,
        )
    }

    /// The pill the open card grew from, while it shows the call under way.
    fn card_from(&self) -> Option<CardFrom> {
        let card = self.calls.card?;
        let attempt = self.call.active()?.attempt;
        (card.attempt == attempt).then_some(card.from)
    }

    /// Whether the card is open on the call under way.
    pub(super) fn call_card_open(&self) -> bool {
        self.card_from().is_some()
    }

    /// The card closes once its pill no longer shows its call: the call ended or moved on, or
    /// the window went to the call's own channel. It never comes back by itself.
    pub(super) fn card_follows_pill(&mut self) {
        let Some(card) = self.calls.card else {
            return;
        };
        let shown =
            matches!(self.call_pill(), Some(Pill::Call(call)) if call.attempt == card.attempt);
        if !shown {
            self.close_call_card();
        }
    }

    /// How much the floating pill sheds now.
    fn pill_shed(&self, pill: &Pill, room: &PillRoom, look: &Look) -> Shed {
        match pill {
            Pill::Call(call) => {
                let (channel, _) = self.call_names(call.account, call.channel);
                call_pill::shed(call, channel, room, &self.calls.slots, look)
            }
            Pill::Ended(_) => Shed::Nothing,
        }
    }

    /// The call's channel and server, by name, for `pill`; "Call" for a channel no longer
    /// listed (a room closed with its channel).
    fn pill_names(&self, pill: &Pill) -> (&str, &str) {
        let (channel, server) = match pill {
            Pill::Call(call) => self.call_names(call.account, call.channel),
            Pill::Ended(ending) => self.call_names(ending.account, ending.channel),
        };
        if channel.is_empty() {
            (crate::strings::call_unnamed(), server)
        } else {
            (channel, server)
        }
    }

    /// The names of `account`'s call channel `channel` and its server, as the list says them;
    /// empty for one no longer listed.
    pub(super) fn call_names(&self, account: AccountId, channel: Uuid) -> (&str, &str) {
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

    /// The floating pill's body, or the collapsed pill: the card opens under it, or folds.
    pub(crate) fn call_pill_body_pressed(&mut self, tx: &mut Tx) {
        self.toggle_call_card(CardFrom::Header, tx);
    }

    /// The name or the line of the pill above the account: the card grows up, or folds.
    pub(crate) fn call_account_body_pressed(&mut self, tx: &mut Tx) {
        self.toggle_call_card(CardFrom::Account, tx);
    }

    fn toggle_call_card(&mut self, from: CardFrom, tx: &mut Tx) {
        if self.card_from() == Some(from) {
            self.close_call_card();
            let body = match from {
                CardFrom::Header => format!("{PILL_PREFIX}-body"),
                CardFrom::Account => format!("{}-body", account::ACCOUNT_PREFIX),
            };
            tx.focus(body, false);
            self.schedule_call_wake(tx);
            return;
        }
        let Some(attempt) = self.call.active().map(|active| active.attempt) else {
            return;
        };
        self.worked_outside();
        self.calls.card = Some(OpenCard { attempt, from });
        self.hold_talkers();
        tx.focus(call_card::CALL_CARD_KEY, true);
    }

    /// Escape or a press outside folds the card.
    pub(crate) fn close_call_card(&mut self) {
        self.calls.card = None;
        self.hold_talkers();
        // A devices menu opened from the card goes with it.
        let from_card = self.nav.menu.as_ref().is_some_and(|menu| {
            menu.trigger == call_card::CARD_MIC_KEY || menu.trigger == call_card::CARD_SPEAKER_KEY
        });
        if from_card {
            self.close_menu();
        }
    }

    /// The pointer came onto the floating pill, or left it.
    pub(crate) fn call_pill_hovered(&mut self, on: bool, tx: &mut Tx) {
        self.calls.pill_hovered = on;
        self.hold_talkers();
        self.schedule_call_wake(tx);
    }

    /// Who the pill shows as talking holds while the pointer is on it or its card is open.
    fn hold_talkers(&mut self) {
        // Only the floating pill shows who talks.
        let floating = self.shown_pill_place() == Some(CardFrom::Header);
        let held = floating && (self.calls.pill_hovered || self.call_card_open());
        self.call_press(Event::TalkersHeld(held));
    }

    /// Leave on a pill or the card: the call they showed.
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

    /// The pill's name slot showing `slot` was laid out `width_pt` wide.
    pub(crate) fn call_slot_measured(&mut self, slot: &str, width_pt: f32) {
        let slots = &mut self.calls.slots;
        if slots.get(slot) == Some(&width_pt) {
            return;
        }
        // A handful of texts at most (the call's name, Connecting, Reconnecting, at a text
        // size or two); a long run of calls doesn't keep them all.
        if slots.len() > 8 {
            slots.clear();
        }
        slots.insert(slot.to_owned(), width_pt);
    }
}

/// The pill that shows the call's controls when they are at `place`.
fn card_from(place: CallControls) -> CardFrom {
    match place {
        CallControls::Floating => CardFrom::Header,
        CallControls::AboveAccount => CardFrom::Account,
    }
}

/// The room the header leaves the floating pill, as last laid out (the pill itself is read
/// only where the card needs it).
pub(super) fn pill_room(shell: &Shell, cx: &Cx<Shell>, look: &Look) -> PillRoom {
    let gap = look.space(SPACE_LG);
    // The title's own parts, never squeezed, and the title pill's padding around them: the
    // title pill itself shrinks for the pill (and stretches with its description). Without a
    // conversation there is neither a title pill nor an actions pill, nor the two gaps
    // `PillRoom::available_pt` counts beside them: they are given back here.
    let title = if shell.tabs.shown().is_some() {
        cx.layout_with(super::title::TITLE_OWN_KEY, |rect| rect[2])
            .map(|own| own + 2.0 * gap)
    } else {
        Some(-2.0 * gap)
    };
    // The folded sidebar's pill keeps its own width (its name is capped, never squeezed), a
    // gap before the title.
    let opener = if shell.sidebar_shown() == Shown::Docked {
        Some(0.0)
    } else {
        cx.layout_with(super::sidebar_view::OPENER_KEY, |rect| rect[2])
            .map(|opener| opener + gap)
    };
    PillRoom {
        header: cx.layout(super::header::HEADER_PILLS_KEY),
        lead_pt: title.zip(opener).map(|(title, opener)| title + opener),
        // An open panel takes the actions pill's place, and its room.
        actions_pt: cx
            .layout_with(super::header::ACTIONS_PILL_KEY, |rect| rect[2])
            .or_else(|| cx.layout_with(super::search::SEARCH_PANEL_KEY, |rect| rect[2]))
            .or_else(|| cx.layout_with(super::pins::PINS_PANEL_KEY, |rect| rect[2])),
        pill: None,
    }
}
