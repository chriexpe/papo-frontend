//! The stage's parts the call viewer (`docs/design.md` §17.7) draws over it: everyone's tiles for
//! its Grid, and the call's controls. Both are keyed apart from the stage's under the viewer, so
//! focus and anchors never land on the copy beneath; the controls leave out the devices' ⌄ (no
//! menu opens over the viewer).
//!
//! Owns these parts; the viewer's frame is `call_viewer`'s.

use rune::{El, row};

use super::controls::{camera_toggle, divider, leave, mic_button, sound_button};
use super::{Shown, arrangement};
use crate::call::shown::Stage;
use crate::call_layout::Room;
use crate::design::{CONTROL_GAP_PT, Look, StageInk};
use crate::shell::Shell;

/// The viewer's controls' keys.
pub(crate) const VIEWER_MIC_KEY: &str = "call-viewer-mic";
pub(crate) const VIEWER_CAMERA_KEY: &str = "call-viewer-camera";
pub(crate) const VIEWER_SOUND_KEY: &str = "call-viewer-sound";
pub(crate) const VIEWER_LEAVE_KEY: &str = "call-viewer-leave";

/// Everyone's tiles in `room`, as the stage lays them out: the viewer's Grid. None outside the
/// call.
pub(crate) fn grid(shown: &Shown<'_>, room: Room, look: &Look) -> Option<El> {
    let Stage::Inside { people, camera, .. } = shown.stage else {
        return None;
    };
    Some(arrangement::arrangement(shown, people, *camera, room, look))
}

/// The call's controls on the viewer, on `look` (its dark one): microphone, camera, sound and
/// Leave, or only the microphone once they faded (`faded`), as its state never fades. The
/// keyboard in them holds them (`viewer_controls_focused`).
pub(crate) fn controls(shown: &Shown<'_>, faded: bool, look: &Look) -> Option<El> {
    let Stage::Inside { mic, camera, .. } = shown.stage else {
        return None;
    };
    let ink = StageInk::of(look);
    let controls =
        row()
            .gap(CONTROL_GAP_PT)
            .center_y()
            .child(mic_button(*mic, VIEWER_MIC_KEY, &ink, look));
    let controls = if faded {
        controls
    } else {
        controls
            .child(camera_toggle(*camera, VIEWER_CAMERA_KEY, &ink, look))
            .child(sound_button(mic.audio, VIEWER_SOUND_KEY, &ink, look))
            .child(divider(&ink))
            .child(leave(&ink, look).key(VIEWER_LEAVE_KEY))
    };
    Some(
        controls.on_focus_within_change(|shell: &mut Shell, focused, tx| {
            shell.call_viewer_controls_focused(focused, tx);
        }),
    )
}
