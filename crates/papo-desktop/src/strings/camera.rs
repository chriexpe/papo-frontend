//! The call's video strings (`docs/design.md` §17.2, §17.6, §17.9, §17.11): the camera's controls,
//! Join with it, what is said when it can't be used or isn't sent, Test camera, and the tiles'
//! names and buttons.

use super::{I18N, Key, catalog};
use crate::camera_source::Refusal;

/// Join's spoken name: how you arrive, microphone and camera.
pub(crate) fn call_join_label(mic_on: bool, camera_on: bool) -> &'static str {
    match (mic_on, camera_on) {
        (true, false) => text!("call.join_label.on"),
        (false, false) => text!("call.join_label.off"),
        (true, true) => text!("call.join_label.on_camera"),
        (false, true) => text!("call.join_label.off_camera"),
    }
}

/// The stage's camera before Join, named for what pressing it chooses.
pub(crate) fn call_join_camera(now_on: bool) -> &'static str {
    if now_on {
        text!("call.join_camera_off")
    } else {
        text!("call.join_camera_on")
    }
}

/// The camera control, named for what pressing it does.
pub(crate) fn call_camera(now_on: bool) -> &'static str {
    if now_on {
        text!("call.camera_off")
    } else {
        text!("call.camera_on")
    }
}

/// The camera's ⌄: the cameras to choose from.
pub(crate) fn call_camera_devices() -> &'static str {
    text!("call.camera_devices")
}

/// The notice when another app holds the camera.
pub(crate) fn call_camera_busy() -> &'static str {
    text!("call.camera_busy")
}

/// The notice when the camera couldn't start, or the server never received it.
pub(crate) fn call_camera_failed() -> &'static str {
    text!("call.camera_failed")
}

/// The notice when turning the camera on was refused before it started.
pub(crate) fn call_camera_refused(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Declined => text!("call.camera_declined"),
        Refusal::NoCamera => text!("call.no_camera"),
        Refusal::Unavailable => text!("call.camera_unreachable"),
    }
}

/// Your tile while the server hasn't received your camera yet.
pub(crate) fn call_camera_starting() -> &'static str {
    text!("call.camera_starting")
}

/// Your tile while your camera, still on, isn't sent for the connection's sake.
pub(crate) fn call_camera_paused() -> &'static str {
    text!("call.camera_paused")
}

/// A person whose camera is on, as a tile is named when nothing else is said of them.
pub(crate) fn call_person_camera(name: &str) -> String {
    template!("call.person_camera", "name" => name)
}

/// Voice and video's Camera row and group.
pub(crate) fn settings_camera() -> &'static str {
    text!("settings.camera")
}

/// The preview's title, beside Test camera.
pub(crate) fn settings_camera_preview() -> &'static str {
    text!("settings.camera_preview")
}

/// The preview's caption.
pub(crate) fn settings_camera_preview_sub() -> &'static str {
    text!("settings.camera_preview_sub")
}

/// Test camera.
pub(crate) fn settings_test_camera() -> &'static str {
    text!("settings.test_camera")
}

/// A screen share's tile: "{name}'s screen".
pub(crate) fn call_screen_of(name: &str) -> String {
    template!("call.screen_of", "name" => name)
}

/// A tile's Spotlight.
pub(crate) fn call_spotlight(name: &str) -> String {
    template!("call.spotlight", "name" => name)
}

/// The spotlit tile's Show everyone: the grid back.
pub(crate) fn call_show_everyone() -> &'static str {
    text!("call.show_everyone")
}

/// A tile's More: the person's menu.
pub(crate) fn call_person_menu(name: &str) -> String {
    template!("call.person_menu", "name" => name)
}
