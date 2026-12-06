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

/// Share screen, or Stop sharing while `sharing`.
pub(crate) fn call_share(sharing: bool) -> &'static str {
    if sharing {
        text!("call.stop_share")
    } else {
        text!("call.share")
    }
}

/// Your share's card on the stage.
pub(crate) fn call_sharing() -> &'static str {
    text!("call.sharing")
}

/// Your share's card while the server hasn't received it yet.
pub(crate) fn call_share_starting() -> &'static str {
    text!("call.share_starting")
}

/// Stop sharing, on your share's card.
pub(crate) fn call_stop_share() -> &'static str {
    text!("call.stop_share")
}

/// A share that couldn't start or be sent.
pub(crate) fn call_share_failed() -> &'static str {
    text!("call.share_failed")
}

/// No `ScreenCast` portal (or none reachable) on this system.
pub(crate) fn call_share_unreachable() -> &'static str {
    text!("call.share_unreachable")
}

/// A screen share's tile: "{name}'s screen".
pub(crate) fn call_screen_of(name: &str) -> String {
    template!("call.screen_of", "name" => name)
}

/// Spoken label for another participant's screen-sharing tile: "{name} is sharing a screen.".
pub(crate) fn call_person_screen(name: &str) -> String {
    template!("call.person_screen", "name" => name)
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

/// The floating video's ✕.
pub(crate) fn call_hide_video() -> &'static str {
    text!("call.hide_video")
}

/// The layout picker's Hide the call, while the call shows here.
pub(crate) fn call_hide_here() -> &'static str {
    text!("call.stage_hide")
}

/// Hide chat, named for what pressing it does.
pub(crate) fn call_chat(hidden: bool) -> &'static str {
    if hidden {
        text!("call.show_chat")
    } else {
        text!("call.hide_chat")
    }
}

/// The video stage's ⌃ (`shrink`), or the shrunk strip's way back.
pub(crate) fn call_shrink(shrink: bool) -> &'static str {
    if shrink {
        text!("call.shrink")
    } else {
        text!("call.grow")
    }
}

/// A tile's (and the floating video's) Full screen: the call viewer.
pub(crate) fn call_full_screen() -> &'static str {
    text!("call.full_screen")
}

/// A tile's Full screen button, naming the participant or screen.
pub(crate) fn call_full_screen_of(name: &str) -> String {
    template!("call.full_screen_of", "name" => name)
}

/// Accessible label for the video stage's resize edge.
pub(crate) fn call_stage_resize() -> &'static str {
    text!("call.stage_resize")
}

/// The call viewer's second line: "Hangout · Lumen · 4 in the call".
pub(crate) fn call_viewer_about(channel: &str, server: &str, count: usize) -> String {
    template!(
        "call.viewer_about",
        "channel" => channel,
        "server" => server,
        "count" => count.to_string()
    )
}

/// The call viewer's first line on its Grid.
pub(crate) fn call_viewer_everyone() -> &'static str {
    text!("call.viewer_everyone")
}

/// A call layout's name (`call_arrangement`).
pub(crate) fn call_layout_name(layout: crate::call_arrangement::CallLayout) -> &'static str {
    use crate::call_arrangement::CallLayout;
    match layout {
        CallLayout::Automatic => text!("call.layout_automatic"),
        CallLayout::Grid => text!("call.layout_grid"),
        CallLayout::Beside => text!("call.layout_beside"),
        CallLayout::Below => text!("call.layout_below"),
        CallLayout::Alone => text!("call.layout_alone"),
    }
}

/// The layout button's spoken name: "Layout: Automatic".
pub(crate) fn call_layout(layout: crate::call_arrangement::CallLayout) -> String {
    template!("call.layout", "name" => call_layout_name(layout))
}

/// The pill's Go to the call.
pub(crate) fn call_go_to_call() -> &'static str {
    text!("call.go_to_call")
}

/// The pill's view button, which opens where the call shows and its layout.
pub(crate) fn call_view_menu() -> &'static str {
    text!("call.view_menu")
}

/// A tile's ⌄: every layout, for this person's tile.
pub(crate) fn call_layouts_of(name: &str) -> String {
    template!("call.layouts_of", "name" => name)
}

/// The layout picker's toggle for the floating video.
pub(crate) fn call_picture_in_picture() -> &'static str {
    text!("call.picture_in_picture")
}
