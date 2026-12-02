//! The shell's side of the camera (`docs/design.md` §17.2, §17.6, §17.9): its presses on the
//! stage and the pill, the camera beside Join, the Camera portal's access asked for on those
//! presses only, the cameras' menu and the pick.
//!
//! Turning the camera on needs access first: a press without it asks the portal and remembers
//! what it was for (the call's camera, the camera beside Join, Test camera, the cameras' menu);
//! the answer does each, if it still makes sense (the call it was pressed in, a Join not yet
//! pressed), or says why not in a notice and leaves the camera off. Nothing else asks: opening a page, a conversation
//! or a call never turns a camera on. Turning it off never waits.
//!
//! Owns these transitions; the access and the camera's source are `camera_source`'s, the call's
//! state `call`'s, Test camera `shell/camera_test.rs`'s.

use papo_sdk::{AccountId, CallAttemptId};
use rune::Tx;

use super::{SettingChoice, Shell};
use crate::call::{CallNotice, Event};
use crate::call_devices::Device;
use crate::camera_portal::CameraAccess;
use crate::camera_source::Readiness;
use crate::menu::{Entry, MenuAction, MenuItem, OpenMenu, Placement};
use crate::settings::RowId;
use crate::strings;
use crate::trusted_domains::host_id;
use crate::voice_settings::ChosenDevice;

/// The stage's ⌄ beside its camera.
pub(crate) const STAGE_CAMERAS_KEY: &str = "call-cameras";

/// What a press asked the camera's access for, done once access is granted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CameraWish {
    /// Turn on the camera of `account`'s call `attempt`.
    Call {
        account: AccountId,
        attempt: CallAttemptId,
    },
    /// Turn on the camera beside Join.
    Join,
    /// Start Test camera.
    Test,
    /// List the cameras in the menu under `trigger`.
    Menu(String),
}

impl Shell {
    /// The call's camera control (the stage, the pill): off at once; on once the camera may be
    /// opened.
    pub(crate) fn call_camera_pressed(&mut self) {
        let Some(active) = self.call.active() else {
            return;
        };
        if active.settings.camera_on {
            self.call_press(Event::CameraPressed);
            return;
        }
        let wish = CameraWish::Call {
            account: active.account,
            attempt: active.attempt,
        };
        self.with_camera(wish);
    }

    /// The camera beside Join: off at once; on once the camera may be opened.
    pub(crate) fn call_join_camera_pressed(&mut self) {
        if self.call.join_camera() {
            self.call_press(Event::JoinCameraPressed);
            return;
        }
        self.with_camera(CameraWish::Join);
    }

    /// Does `wish` now if the camera may be opened, else asks for access first; every wish made
    /// while it is asked for is done (or refused) with the answer.
    pub(super) fn with_camera(&mut self, wish: CameraWish) {
        let Some(media) = &self.voice.media else {
            // No engine (tests without one): nothing can open a camera.
            self.camera_wish_refused(&wish);
            return;
        };
        if media.devices.camera().readiness() == Readiness::Ready {
            self.camera_wish_granted(wish);
            return;
        }
        if !self.calls.camera_wishes.contains(&wish) {
            self.calls.camera_wishes.push(wish);
        }
        // Only a request that is made marks the access as asked for, so a press before the SDK
        // opened is asked again on the next one rather than waiting for good.
        let asks = self.sdk.is_some() && media.devices.camera().begin_asking();
        if asks {
            self.ask_camera_access();
        }
    }

    /// Asks the Camera portal, on the SDK's runtime: an unanswered dialog never holds the window
    /// or quitting up. Only called with the SDK open.
    fn ask_camera_access(&self) {
        let Some(sdk) = &self.sdk else {
            return;
        };
        let updates = sdk.updates();
        sdk.run(move |_client| async move {
            let access = match zbus::Connection::session().await {
                Ok(connection) => crate::camera_portal::ask(&connection).await,
                Err(error) => {
                    log::warn!("no session bus for the Camera portal: {error}");
                    CameraAccess::NoPortal
                }
            };
            updates.send_tx(move |shell, tx| shell.camera_access_answered(access, tx));
        });
    }

    /// The portal answered: every wish waiting for it is done, or a notice says why not.
    pub(super) fn camera_access_answered(&mut self, access: CameraAccess, tx: &mut Tx) -> bool {
        let Some(media) = &self.voice.media else {
            return false;
        };
        let answer = media.devices.camera().answered(access);
        let wishes = std::mem::take(&mut self.calls.camera_wishes);
        match answer {
            Ok(()) => {
                for wish in wishes {
                    self.camera_wish_granted(wish);
                }
            }
            Err(refusal) => {
                for wish in &wishes {
                    self.camera_wish_refused(wish);
                }
                self.call_notice(CallNotice::CameraRefused(refusal), tx);
            }
        }
        true
    }

    /// `wish` can't be done: what waited for it stops waiting.
    fn camera_wish_refused(&mut self, wish: &CameraWish) {
        if *wish == CameraWish::Test {
            self.voice.camera_test = None;
        }
    }

    /// Join was pressed: the camera beside it goes as it is, so a wish to turn it on, still
    /// waiting for access, is dropped (it would turn the camera on for a later Join).
    pub(super) fn join_camera_settled(&mut self) {
        self.calls
            .camera_wishes
            .retain(|wish| *wish != CameraWish::Join);
    }

    /// `wish`, now that the camera may be opened, if it still makes sense.
    fn camera_wish_granted(&mut self, wish: CameraWish) {
        match wish {
            CameraWish::Call { account, attempt } => {
                // Only the call it was pressed in, and only if its camera is still off.
                let same_call = self.call.active().is_some_and(|active| {
                    active.account == account
                        && active.attempt == attempt
                        && !active.settings.camera_on
                });
                if same_call {
                    self.call_press(Event::CameraPressed);
                }
            }
            CameraWish::Join => {
                if !self.call.join_camera() {
                    self.call_press(Event::JoinCameraPressed);
                }
            }
            CameraWish::Test => self.camera_test_may_start(),
            CameraWish::Menu(trigger) => self.list_cameras(trigger),
        }
        self.follow_call_videos();
    }

    /// The stage's ⌄ beside the camera, the card's Camera ›, or Voice and video's Camera row:
    /// the cameras, once listed (listing needs access, so opening the menu is a press that may
    /// ask).
    pub(crate) fn open_camera_menu(&mut self, trigger: String, tx: &mut Tx) {
        // A settings row's menu hangs under its end, the stage's under its ⌄, the card's
        // beside its row (§1).
        let placement = if trigger.starts_with("settings-") {
            Placement::BelowEnd(trigger.clone())
        } else if trigger == STAGE_CAMERAS_KEY {
            Placement::Below(trigger.clone())
        } else {
            Placement::Beside(trigger.clone())
        };
        self.nav.menu = Some(OpenMenu::with_entries(
            placement,
            trigger.clone(),
            self.camera_items().into_iter().map(Entry::Item).collect(),
            crate::design::DEVICE_MENU_WIDTH_PT,
        ));
        tx.focus(crate::menu::MENU_KEY, true);
        self.with_camera(CameraWish::Menu(trigger));
    }

    /// Lists the cameras off the UI thread, then rebuilds the menu under `trigger` if it is
    /// still open.
    fn list_cameras(&self, trigger: String) {
        let (Some(sdk), Some(media)) = (&self.sdk, &self.voice.media) else {
            return;
        };
        let devices = std::sync::Arc::clone(&media.devices);
        let updates = sdk.updates();
        sdk.run(move |_client| async move {
            let listed = tokio::task::spawn_blocking(move || devices.camera().list())
                .await
                .ok()
                .flatten();
            let Some(listed) = listed else {
                return;
            };
            let cameras: Vec<Device> = listed
                .into_iter()
                .map(|camera| Device {
                    id: camera.id.as_str().to_owned(),
                    name: camera.name,
                })
                .collect();
            updates.send(move |shell| shell.cameras_listed(cameras, &trigger));
        });
    }

    /// The cameras present now; an open cameras' menu shows them.
    fn cameras_listed(&mut self, cameras: Vec<Device>, trigger: &str) -> bool {
        self.voice.cameras = Some(cameras);
        let open_here = self
            .nav
            .menu
            .as_ref()
            .is_some_and(|menu| menu.trigger == trigger);
        if open_here {
            let items = self.camera_items().into_iter().map(Entry::Item).collect();
            if let Some(menu) = self.nav.menu.as_mut() {
                menu.entries = items;
            }
        }
        open_here
    }

    /// System default, then each camera listed, the chosen one ticked; a chosen one not listed
    /// stays, ticked (with "Not connected" once the list is known).
    fn camera_items(&self) -> Vec<MenuItem> {
        let chosen = self.voice_settings().camera.as_ref();
        let listed = self.voice.cameras.as_deref().unwrap_or_default();
        let mut items = vec![
            MenuItem::plain(
                "device-camera-default",
                strings::settings_system_default(),
                MenuAction::Setting(SettingChoice::Camera(None)),
                false,
            )
            .with_radio(chosen.is_none()),
        ];
        for camera in listed {
            let key = host_id(&camera.id);
            items.push(
                MenuItem::plain(
                    &format!("device-camera-{key}"),
                    &camera.name,
                    MenuAction::Setting(SettingChoice::Camera(Some(key))),
                    false,
                )
                .with_radio(chosen.is_some_and(|chosen| chosen.id == camera.id)),
            );
        }
        if let Some(chosen) = chosen.filter(|chosen| !listed.iter().any(|c| c.id == chosen.id)) {
            let key = host_id(&chosen.id);
            items.push(
                MenuItem::plain(
                    &format!("device-camera-{key}"),
                    &chosen.name,
                    MenuAction::Setting(SettingChoice::Camera(Some(key))),
                    false,
                )
                .with_sub(
                    self.voice
                        .cameras
                        .is_some()
                        .then(|| strings::settings_device_missing().to_owned()),
                )
                .with_radio(true),
            );
        }
        items
    }

    /// The cameras' menu's pick: camera `key`, or the system default. Saved with its name,
    /// handed to the camera's source, and passed on to the call, whose open camera reopens.
    pub(super) fn camera_chosen(&mut self, key: Option<u64>, tx: &mut Tx) {
        let picked = match key {
            None => None,
            Some(key) => {
                let listed = self
                    .voice
                    .cameras
                    .as_ref()
                    .and_then(|cameras| cameras.iter().find(|camera| host_id(&camera.id) == key))
                    .map(|Device { id, name }| ChosenDevice {
                        id: id.clone(),
                        name: name.clone(),
                    });
                let chosen = self
                    .voice_settings()
                    .camera
                    .clone()
                    .filter(|chosen| host_id(&chosen.id) == key);
                // A camera that left the list since the menu opened can't be picked.
                let Some(camera) = listed.or(chosen) else {
                    return;
                };
                Some(camera)
            }
        };
        if let Some(media) = &self.voice.media {
            media
                .devices
                .camera()
                .choose(picked.as_ref().map(|camera| camera.id.clone()));
        }
        let mut next = self.voice.store.settings().clone();
        next.camera = picked;
        self.set_voice(next, Some(RowId::Camera), tx);
        // A call's camera reopens with it; Test camera's own capture starts again with it.
        self.call_press(Event::DevicesChanged);
        self.restart_own_camera_test();
    }
}
