//! The device menus (`docs/design.md` §17.6, §17.9): Microphone ⌄ and Speaker ⌄ on the Voice
//! and video page, the ⌄ on the stage's microphone (Microphone with its devices, Speaker with
//! its devices, then Voice and video settings, grown below the button), and the call card's
//! Microphone › and Speaker ›. One list of items serves all of them: System default, then each
//! device present, the chosen one ticked; a chosen device that isn't connected stays listed,
//! ticked, with "Not connected" under it. Where the devices can't be listed at all, System
//! default, which calls then use, is the only item.
//!
//! A pick is saved with the device's name, handed to the devices calls open, and passed on to
//! the call under way, which reopens only what should change; the same device picked again is
//! tried again. A menu that is open when the list
//! changes lists the change.
//!
//! Owns the menus and the pick; the devices are `call_devices`', the setting `voice_settings`'.

use papo_sdk::AudioDeviceKind;
use rune::Tx;

use super::{SettingChoice, Shell};
use crate::call::Event;
use crate::call_devices::Device;
use crate::menu::{Entry, MenuAction, MenuItem, OpenMenu, Placement};
use crate::settings::RowId;
use crate::strings;
use crate::trusted_domains::host_id;
use crate::voice_settings::ChosenDevice;

/// The stage's ⌄ beside its microphone.
pub(crate) const STAGE_DEVICES_KEY: &str = "call-devices";

/// Where an open devices menu came from, so a new listing can rebuild it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DeviceMenu {
    /// A Voice and video row, or the card's row, for one kind; its trigger's key.
    Kind(AudioDeviceKind, String),
    /// The stage's ⌄: both kinds and the settings.
    Stage,
}

/// A device's key in a menu pick: the same in every run, whatever the list's order.
fn device_key(id: &str) -> u64 {
    host_id(id)
}

impl Shell {
    /// A Voice and video device row, or the card's: its menu under it (`trigger`).
    pub(crate) fn open_device_menu(&mut self, kind: AudioDeviceKind, trigger: String, tx: &mut Tx) {
        self.want_devices();
        let items = self.device_items(kind);
        let placement = if trigger.starts_with("settings-") {
            Placement::BelowEnd(trigger.clone())
        } else {
            Placement::Beside(trigger.clone())
        };
        self.nav.menu = Some(OpenMenu::new(placement, trigger.clone(), items));
        self.voice_menu = Some(DeviceMenu::Kind(kind, trigger));
        tx.focus(crate::menu::MENU_KEY, true);
    }

    /// The stage's ⌄: Microphone and Speaker with their devices, then Voice and video settings,
    /// grown below it.
    pub(crate) fn open_stage_devices(&mut self, tx: &mut Tx) {
        self.want_devices();
        self.nav.menu = Some(self.stage_devices_menu());
        self.voice_menu = Some(DeviceMenu::Stage);
        tx.focus(crate::menu::MENU_KEY, true);
    }

    fn stage_devices_menu(&self) -> OpenMenu {
        let mut entries = vec![Entry::Header(strings::settings_microphone().to_owned())];
        entries.extend(
            self.device_items(AudioDeviceKind::Microphone)
                .into_iter()
                .map(Entry::Item),
        );
        entries.push(Entry::Divider);
        entries.push(Entry::Header(strings::settings_speaker().to_owned()));
        entries.extend(
            self.device_items(AudioDeviceKind::Speaker)
                .into_iter()
                .map(Entry::Item),
        );
        entries.push(Entry::Divider);
        entries.push(Entry::Item(
            MenuItem::plain(
                "call-devices-settings",
                strings::call_devices_settings(),
                MenuAction::Setting(SettingChoice::VoiceSettings),
                false,
            )
            .with_icon(&crate::icons::GEAR),
        ));
        OpenMenu::with_entries(
            Placement::Below(STAGE_DEVICES_KEY.to_owned()),
            STAGE_DEVICES_KEY.to_owned(),
            entries,
            crate::design::DEVICE_MENU_WIDTH_PT,
        )
    }

    /// System default, then each device of `kind` present, the chosen one ticked; a chosen one
    /// not connected stays, ticked, with "Not connected".
    fn device_items(&self, kind: AudioDeviceKind) -> Vec<MenuItem> {
        // Without a catalog, calls use the system's devices: that is all there is to pick.
        let chosen = self
            .chosen_device(kind)
            .filter(|_| !self.voice.catalog_failed);
        let listed = self
            .voice
            .lists
            .as_ref()
            .map(|lists| lists.of(kind))
            .unwrap_or_default();
        let tag = match kind {
            AudioDeviceKind::Microphone => "mic",
            AudioDeviceKind::Speaker => "speaker",
        };
        let mut items = vec![
            MenuItem::plain(
                &format!("device-{tag}-default"),
                strings::settings_system_default(),
                MenuAction::Setting(SettingChoice::Device(kind, None)),
                false,
            )
            .with_radio(chosen.is_none()),
        ];
        for device in listed {
            let key = device_key(&device.id);
            items.push(
                MenuItem::plain(
                    &format!("device-{tag}-{key}"),
                    &device.name,
                    MenuAction::Setting(SettingChoice::Device(kind, Some(key))),
                    false,
                )
                .with_radio(chosen.is_some_and(|chosen| chosen.id == device.id)),
            );
        }
        // The lists are known: a chosen device not among them isn't connected.
        let missing = chosen.filter(|chosen| {
            self.voice.lists.is_some() && !listed.iter().any(|device| device.id == chosen.id)
        });
        // Before the lists are known, the chosen device is all there is to show of it.
        let unlisted = chosen.filter(|_| self.voice.lists.is_none());
        if let Some(chosen) = missing.or(unlisted) {
            let key = device_key(&chosen.id);
            items.push(
                MenuItem::plain(
                    &format!("device-{tag}-{key}"),
                    &chosen.name,
                    MenuAction::Setting(SettingChoice::Device(kind, Some(key))),
                    false,
                )
                .with_sub(
                    missing
                        .is_some()
                        .then(|| strings::settings_device_missing().to_owned()),
                )
                .with_radio(true),
            );
        }
        items
    }

    /// The device chosen for `kind`, if one is.
    pub(super) fn chosen_device(&self, kind: AudioDeviceKind) -> Option<&ChosenDevice> {
        let settings = self.voice_settings();
        match kind {
            AudioDeviceKind::Microphone => settings.microphone.as_ref(),
            AudioDeviceKind::Speaker => settings.speaker.as_ref(),
        }
    }

    /// A device menu's pick: the device keyed `key`, or the system default.
    pub(super) fn device_chosen(&mut self, kind: AudioDeviceKind, key: Option<u64>, tx: &mut Tx) {
        self.voice_menu = None;
        let picked = match key {
            None => None,
            Some(key) => {
                let listed = self
                    .voice
                    .lists
                    .as_ref()
                    .and_then(|lists| {
                        lists
                            .of(kind)
                            .iter()
                            .find(|device| device_key(&device.id) == key)
                    })
                    .map(|Device { id, name }| ChosenDevice {
                        id: id.clone(),
                        name: name.clone(),
                    });
                let chosen = self
                    .chosen_device(kind)
                    .filter(|chosen| device_key(&chosen.id) == key)
                    .cloned();
                // A device that left the list since the menu opened can't be picked.
                let Some(device) = listed.or(chosen) else {
                    return;
                };
                Some(device)
            }
        };
        let mut next = self.voice.store.settings().clone();
        let (slot, row) = match kind {
            AudioDeviceKind::Microphone => (&mut next.microphone, RowId::Microphone),
            AudioDeviceKind::Speaker => (&mut next.speaker, RowId::Speaker),
        };
        let again = *slot == picked;
        slot.clone_from(&picked);
        // A device changed reaches the devices and the call with the setting (`voice`).
        self.set_voice(next, Some(row), tx);
        if again {
            // The same device picked again is tried again, if it had failed.
            if let Some(media) = &self.voice.media {
                media.devices.choose(kind, picked.map(|device| device.id));
            }
            self.call_step(Event::DevicesChanged, tx);
            if kind == AudioDeviceKind::Microphone {
                self.restart_microphone_test();
            }
        }
    }

    /// The device lists changed: an open devices menu lists them anew.
    pub(super) fn device_menu_relisted(&mut self) {
        let Some(open) = self.voice_menu.clone() else {
            return;
        };
        let still_open = self.nav.menu.as_ref().is_some_and(|menu| match &open {
            DeviceMenu::Stage => menu.trigger == STAGE_DEVICES_KEY,
            DeviceMenu::Kind(_, trigger) => menu.trigger == *trigger,
        });
        if !still_open {
            self.voice_menu = None;
            return;
        }
        match open {
            DeviceMenu::Stage => self.nav.menu = Some(self.stage_devices_menu()),
            DeviceMenu::Kind(kind, _) => {
                let items: Vec<Entry> = self
                    .device_items(kind)
                    .into_iter()
                    .map(Entry::Item)
                    .collect();
                if let Some(menu) = self.nav.menu.as_mut() {
                    menu.entries = items;
                }
            }
        }
    }
}
