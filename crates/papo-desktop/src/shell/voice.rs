//! The shell's side of Voice and video (`docs/design.md` §17.9) and of the devices calls use:
//! the settings shown and saved, a volume's drag (heard at once, saved when it lets go), the
//! settings handed to the call state, and the device catalog's start and its listings.
//!
//! The catalog starts the first time something needs it (a Join, the Voice and video page, a
//! devices menu, a call starting), off the UI thread; from then on every change to the list
//! reaches the call under way through the fenced control path, so a chosen device that comes
//! back is used again. The page's rows are `settings::rows::voice`'s; the tests and the device
//! menus are `settings_voice`' and `device_menu`'s.

use std::sync::Arc;

use rune::Tx;

use super::Shell;
use crate::call::{Event, VoicePrefs};
use crate::call_devices::{self, CallDevices, DeviceLists};
use crate::sdk_bridge::Updates;
use crate::settings::RowId;
use crate::settings::Target;
use crate::settings::rows::{Meter, VoiceFacts};
use crate::voice_settings::{VoiceSettings, VoiceStore};

/// What the call engine was made with that the settings reach: the devices it opens and the
/// device tests on them. None in tests and before the window takes them (`lib`).
pub(crate) struct EngineParts {
    pub(crate) devices: Arc<CallDevices>,
    pub(crate) tests: papo_call::DeviceTests,
}

/// Voice and video as the shell holds it.
#[derive(Default)]
pub(crate) struct VoiceSide {
    pub(super) store: VoiceStore,
    /// A volume being dragged: drawn and heard, saved when it lets go.
    pub(super) draft: Option<VoiceSettings>,
    pub(super) media: Option<EngineParts>,
    /// The catalog was asked to start.
    catalog_asked: bool,
    /// The devices present, once listed.
    pub(super) lists: Option<DeviceLists>,
    /// Whether `papo-call` runs noise suppression and echo cancellation here, once known.
    pub(super) processing_available: bool,
    /// The settings row behind the latest change, if a row asked.
    latest_row: Option<RowId>,
    /// Test microphone, while it runs.
    pub(super) mic_test: Option<super::settings_voice::MicTest>,
    /// Play a test sound, while it plays.
    pub(super) test_sound: Option<super::settings_voice::Playing>,
    /// Numbers the tests started: a level or an end heard from an earlier one is dropped.
    pub(super) tests_started: u64,
}

impl Shell {
    /// Takes the call engine's devices and tests (`lib`), before the SDK opens.
    pub(crate) fn adopt_call_media(
        &mut self,
        devices: Arc<CallDevices>,
        tests: papo_call::DeviceTests,
    ) {
        self.voice.media = Some(EngineParts { devices, tests });
    }

    /// The settings drawn: a volume's drag while one runs, else the saved ones.
    pub(crate) fn voice_settings(&self) -> &VoiceSettings {
        self.voice
            .draft
            .as_ref()
            .unwrap_or_else(|| self.voice.store.settings())
    }

    /// What the Voice and video page shows.
    pub(crate) fn voice_facts(&self) -> VoiceFacts<'_> {
        VoiceFacts {
            settings: self.voice_settings(),
            processing_available: self.voice.processing_available,
            meter: self
                .voice
                .mic_test
                .as_ref()
                .map_or(Meter::Off, |test| Meter::Testing {
                    level_dbov: test.level_dbov,
                }),
        }
    }

    /// What the call state takes of `settings`.
    pub(super) fn voice_prefs(settings: &VoiceSettings) -> VoicePrefs {
        VoicePrefs {
            volumes: settings.volumes(),
            processing: settings.processing(),
            join_mic_off: settings.join_mic_off,
        }
    }

    /// Reads Voice and video from this device's settings file, at launch.
    pub(super) fn read_voice(&mut self, prefs: &rune::prefs::Prefs) {
        self.voice.store = VoiceStore::read(prefs);
        let prefs = Self::voice_prefs(self.voice.store.settings());
        // No call runs yet: nothing to send.
        drop(self.call.step(Event::VoiceSet(prefs), (self.instants)()));
    }

    /// Shows and saves `settings`; `row` is the settings row that asked, if any. The call
    /// under way and the next Join follow at once.
    pub(crate) fn set_voice(&mut self, settings: VoiceSettings, row: Option<RowId>, tx: &mut Tx) {
        self.voice.draft = None;
        self.voice.latest_row = row;
        if let Some(next) = self.voice.store.change(settings) {
            self.write_voice(next, row, tx);
        }
        self.voice_in_effect();
    }

    /// A volume being dragged: heard in the call and the test at once, saved when it lets go.
    pub(super) fn draw_voice(&mut self, settings: VoiceSettings) {
        self.voice.draft = Some(settings);
        self.voice_in_effect();
    }

    /// A volume's drag ended without letting go: what it drew goes.
    pub(super) fn voice_drag_cancelled(&mut self) {
        if self.voice.draft.take().is_some() {
            self.voice_in_effect();
        }
    }

    /// The settings drawn, in effect: the call state and Test microphone follow them.
    fn voice_in_effect(&mut self) {
        let prefs = Self::voice_prefs(self.voice_settings());
        self.call_press(Event::VoiceSet(prefs));
        self.mic_test_volume();
    }

    fn write_voice(&mut self, settings: VoiceSettings, row: Option<RowId>, tx: &mut Tx) {
        let write = self.voice.store.write_of(&settings);
        self.run_write(
            write,
            move |shell, ok, tx| shell.voice_written(settings, row, ok, tx),
            tx,
        );
    }

    /// The write of `settings` landed, or did not: a failure takes them back and shows under
    /// the row that asked.
    fn voice_written(
        &mut self,
        settings: VoiceSettings,
        row: Option<RowId>,
        ok: bool,
        tx: &mut Tx,
    ) {
        if !ok {
            log::warn!("a Voice and video setting was not saved");
        }
        let before = self.voice.store.settings().clone();
        let next = self.voice.store.written(settings.clone(), ok);
        if let (Some(panel), Some(row)) = (self.settings.as_mut(), row) {
            panel.saved(row, Target::Voice(settings), ok);
        }
        if !ok {
            self.devices_follow_settings(&before);
            self.voice_in_effect();
        }
        if let Some(next) = next {
            // The change that waited is the latest one: its row hears.
            self.write_voice(next, self.voice.latest_row, tx);
        }
    }

    /// The pending write of Voice and video, for the window closing.
    pub(super) fn voice_pending_write(&self) -> Option<crate::device_settings::Write> {
        self.voice.store.pending_write()
    }

    /// Starts the device catalog, unless it was asked to already: off the UI thread, and its
    /// listings and changes come back here.
    pub(crate) fn want_devices(&mut self) {
        if self.voice.catalog_asked {
            return;
        }
        let (Some(media), Some(sdk)) = (&self.voice.media, &self.sdk) else {
            return;
        };
        self.voice.catalog_asked = true;
        let devices = Arc::clone(&media.devices);
        sdk.watch(move |_client, updates| watch_devices(devices, updates));
    }

    /// The devices present now; `processing` once, with the first listing. A later change
    /// reaches the call under way, and an open devices menu lists it. Returns whether the view
    /// changed.
    pub(crate) fn call_devices_listed(
        &mut self,
        lists: DeviceLists,
        processing: Option<bool>,
        tx: &mut Tx,
    ) -> bool {
        if let Some(available) = processing {
            self.voice.processing_available = available;
        } else {
            // A device came, went or changed: the call reopens what should change.
            self.call_step(Event::DevicesChanged, tx);
        }
        if self.voice.lists.as_ref() == Some(&lists) && processing.is_none() {
            return false;
        }
        self.voice.lists = Some(lists);
        self.device_menu_relisted();
        true
    }

    /// The choice handed to the devices is the one `before` held: a choice whose save failed
    /// is taken back there too.
    fn devices_follow_settings(&self, before: &VoiceSettings) {
        let now = self.voice.store.settings();
        let Some(media) = &self.voice.media else {
            return;
        };
        if now.microphone != before.microphone {
            media.devices.choose(
                papo_sdk::AudioDeviceKind::Microphone,
                now.microphone.as_ref().map(|device| device.id.clone()),
            );
        }
        if now.speaker != before.speaker {
            media.devices.choose(
                papo_sdk::AudioDeviceKind::Speaker,
                now.speaker.as_ref().map(|device| device.id.clone()),
            );
        }
    }
}

/// Starts the catalog off the UI thread, then posts its listing and each later change until the
/// exit fence.
async fn watch_devices(devices: Arc<CallDevices>, updates: Updates<Shell>) {
    let started = tokio::task::spawn_blocking(move || {
        let selected = devices.start()?;
        // GStreamer is up once the catalog runs.
        Some((selected, papo_call::audio_processing_available()))
    })
    .await;
    let Ok(Some((selected, processing))) = started else {
        return;
    };
    let mut changes = call_devices::changes(&selected);
    let lists = call_devices::listed(&selected);
    updates.send_tx(move |shell, tx| shell.call_devices_listed(lists, Some(processing), tx));
    while changes.changed().await {
        let lists = call_devices::listed(&selected);
        updates.send_tx(move |shell, tx| shell.call_devices_listed(lists, None, tx));
    }
}
