//! The shell's side of a person's menu in a call (`docs/design.md` §17.6): opening it beside
//! their row on the call card, its body, their volume for you (heard at once, kept on this
//! device once let go) and what its items do.
//!
//! The menu's look is `call_card::person_menu`'s; the volumes' rule is `call`'s, where they are
//! kept `call_volumes`'.

use papo_sdk::{PlaybackSettings, Uuid};
use rune::{El, Tx};

use super::Shell;
use crate::call::Event;
use crate::call_card::person_menu::{self, CallPerson};
use crate::design::Look;
use crate::menu::{CallPersonAction, CardView, OpenMenu, Placement};
use crate::timeline::TimelineKey;

impl Shell {
    /// A person's row on the card: their menu beside it.
    pub(crate) fn call_card_person_pressed(&mut self, user: Uuid, row_key: String, tx: &mut Tx) {
        self.open_call_person(user, false, row_key, tx);
    }

    /// A tile's More, or a secondary click on it: the person's menu beside `anchor`.
    pub(crate) fn call_tile_person_pressed(
        &mut self,
        tile: crate::call_spotlight::TileKey,
        anchor: String,
        tx: &mut Tx,
    ) {
        let from_screen = tile.kind == papo_sdk::VideoKind::Screen;
        self.open_call_person(tile.user, from_screen, anchor, tx);
    }

    fn open_call_person(&mut self, user: Uuid, from_screen: bool, row_key: String, tx: &mut Tx) {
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
            from_screen,
        });
        self.nav.menu = Some(menu);
        tx.focus(person_menu::VOLUME_KEY, true);
    }

    /// The open person's menu's body; none once they left the call, or stopped the share whose
    /// tile it opened from (the menu then closes).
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
        let sharing = participant
            .device
            .is_some_and(|device| device.screen_sharing);
        if person.from_screen && !sharing {
            return None;
        }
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

    /// A drag on `user`'s volume was cancelled: the volume it reached is kept.
    pub(crate) fn call_volume_kept(&mut self, user: Uuid, tx: &mut Tx) {
        let volume = self.call.volume(user);
        self.set_call_volume(user, volume, true, tx);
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
}
