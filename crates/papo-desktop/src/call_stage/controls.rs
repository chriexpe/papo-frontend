//! The stage's controls (`docs/design.md` §17.2): 40 pt squircles, white at 10 % at rest; off
//! where you'd expect on (microphone, sound) in washed `danger`; on where you'd expect off (the
//! camera) in the accent; Leave the one solid red; Join in the accent, after the microphone and
//! camera you arrive with; the microphone's ⌄ for the devices and the camera's for the cameras;
//! the ring and "Connecting…" before them until the call answers. Each press goes to the shell
//! (`shell/calls.rs`, `shell/call_camera.rs`, `shell/device_menu.rs`).

use papo_sdk::LocalAudio;
use rune::{El, Icon, LoopSpec, el, icon, row, text};

use super::stage_controls::ControlsExtra;
use super::{CAMERA_KEY, CHAT_KEY, JOIN_KEY, LEAVE_KEY, MIC_KEY, SHARE_KEY, SOUND_KEY};
use crate::call::pill::Problem;
use crate::call::shown::{JoinControls, YourCamera, YourMic};
use crate::call_pill::parts::problem_colour;
use crate::design::STRIP_RING_PT;
use crate::design::{
    CONTROL_DIVIDER_MARGIN_PT, CONTROL_DIVIDER_PT, CONTROL_GAP_PT, CONTROL_ICON_PT, CONTROL_PT,
    CONTROL_RADIUS, DEVICES_CARET_ICON_PT, DEVICES_CARET_PT, DEVICES_SPLIT_PT, FOCUS_RING_PT,
    JOIN_PAD_PT, LEAVE_WIDTH_PT, Look, ROW_ICON_PT, SPACE_MD, SPACE_SM, SPINNER_PERIOD_S, StageInk,
    TYPE_BODY_STRONG, TYPE_SMALL,
};
use crate::icons::{
    CAMERA, CAMERA_OFF, CHAT, CHAT_OFF, CHEVRON_DOWN, HEADPHONES, HEADPHONES_OFF, LEAVE_CALL, MIC,
    MIC_OFF, SCREEN_SHARE, SPINNER,
};
use crate::shell::Shell;
use crate::shell::call_camera::STAGE_CAMERAS_KEY;
use crate::shell::device_menu::STAGE_DEVICES_KEY;
use crate::strings;

/// The ring and "Connecting…", before the controls until the call answers.
pub(super) fn connecting(look: &Look) -> El {
    status(Problem::Connecting, look)
}

/// What is wrong with the call, before its controls, as the pill says it (§17.3): Connecting
/// and Reconnecting with the ring, Weak connection without, Reconnecting winning.
pub(super) fn status(problem: Problem, look: &Look) -> El {
    let colour = problem_colour(problem, look);
    let words = match problem {
        Problem::Connecting => strings::call_connecting(),
        Problem::Reconnecting => strings::call_reconnecting(),
        Problem::Weak => strings::call_weak(),
    };
    row()
        .key("call-stage-status")
        .gap(look.space(SPACE_MD))
        .mr(look.space(SPACE_SM))
        .center_y()
        .role("status")
        .children(problem.ringed().then(|| {
            icon(&SPINNER, ROW_ICON_PT)
                .color(colour)
                .looping(LoopSpec::rotation(SPINNER_PERIOD_S))
                .a11y_hidden()
        }))
        .child(text(words).font(look.font(TYPE_SMALL)).color(colour))
}

/// Before Join: the microphone and camera you arrive with, then Join.
pub(super) fn join_controls(join: JoinControls, ink: &StageInk, look: &Look) -> El {
    let (mark, tone) = if join.mic_on {
        (&MIC, Tone::Rest)
    } else {
        (&MIC_OFF, Tone::Off)
    };
    let mic = control(MIC_KEY, mark, tone, ink, look)
        .label(strings::call_join_mic(join.mic_on))
        .on_press(|shell: &mut Shell| shell.call_join_mic_pressed());
    let mic = with_caret(mic, Caret::Devices, tone, ink, look);
    let camera = camera_button(join.camera_on, ink, look)
        .label(strings::call_join_camera(join.camera_on))
        .on_press(|shell: &mut Shell| shell.call_join_camera_pressed());
    let camera = with_caret(
        camera,
        Caret::Cameras,
        camera_tone(join.camera_on),
        ink,
        look,
    );
    let join_button = row()
        .key(JOIN_KEY)
        .h(CONTROL_PT)
        .px(JOIN_PAD_PT)
        .center()
        .radius(look.radius(CONTROL_RADIUS))
        .fill(look.palette.accent)
        .hover(ink.join_hover)
        .role("button")
        .label(strings::call_join_label(join.mic_on, join.camera_on))
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press(|shell: &mut Shell| shell.call_join_pressed())
        .child(
            text(strings::call_join())
                .font(look.font(TYPE_BODY_STRONG))
                .color(look.palette.accent_on)
                .a11y_hidden(),
        );
    row()
        .gap(CONTROL_GAP_PT)
        .center_y()
        .child(mic)
        .child(camera)
        .child(join_button)
}

/// The controls of the call you are in: microphone, camera, Share screen (Stop sharing while
/// `sharing`), sound, a divider, Leave.
pub(super) fn call_controls(
    mic: YourMic,
    camera: YourCamera,
    sharing: bool,
    extra: ControlsExtra,
    ink: &StageInk,
    look: &Look,
) -> El {
    let chat = extra.chat_hidden.map(|hidden| {
        let (mark, tone) = if hidden {
            (&CHAT, Tone::On)
        } else {
            (&CHAT_OFF, Tone::Rest)
        };
        control(CHAT_KEY, mark, tone, ink, look)
            .label(strings::call_chat(hidden))
            .on_press(|shell: &mut Shell| shell.call_chat_pressed())
    });
    let mut controls = row().gap(CONTROL_GAP_PT).center_y();
    // The stage's size, layout and full screen, first and apart: never over a tile's corner
    // (Christian, 2026-12-01).
    let leading = super::stage_controls::leading(extra, ink, look);
    if !leading.is_empty() {
        controls = controls.children(leading).child(divider(ink));
    }
    let mut controls = controls
        .child(mic_control(mic, ink, look))
        .child(camera_control(camera, ink, look))
        .child(share_control(sharing, ink, look))
        .child(sound_control(mic.audio, ink, look))
        .child(divider(ink));
    // Hide chat only on the video stage, between its own dividers (§17.2).
    if let Some(chat) = chat {
        controls = controls.child(chat).child(divider(ink));
    }
    controls.child(leave(ink, look))
}

/// The call's microphone: off (`danger` washed) while muted or while sound is off, the
/// strongest off state.
fn mic_control(mic: YourMic, ink: &StageInk, look: &Look) -> El {
    with_caret(
        mic_button(mic, MIC_KEY, ink, look),
        Caret::Devices,
        mic_tone(mic.audio),
        ink,
        look,
    )
}

/// The microphone's button alone, keyed `key`, without its ⌄; ringed in `call.speaking` while
/// push to talk sends it.
pub(super) fn mic_button(mic: YourMic, key: &'static str, ink: &StageInk, look: &Look) -> El {
    let on = !mic.audio.mic_muted();
    let mark = if on { &MIC } else { &MIC_OFF };
    let button = control(key, mark, mic_tone(mic.audio), ink, look)
        .label(strings::call_mic(on))
        .on_press(|shell: &mut Shell| shell.call_mic_pressed());
    if mic.pushing {
        button.outline(STRIP_RING_PT, STRIP_RING_PT, look.palette.call_speaking)
    } else {
        button
    }
}

/// The microphone on is at rest; off, the strongest off.
fn mic_tone(audio: LocalAudio) -> Tone {
    if audio.mic_muted() {
        Tone::Off
    } else {
        Tone::Rest
    }
}

/// The call's camera: the accent while on (starting and paused included: it is on), at rest
/// while off; its ⌄ opens the cameras.
fn camera_control(camera: YourCamera, ink: &StageInk, look: &Look) -> El {
    with_caret(
        camera_toggle(camera, CAMERA_KEY, ink, look),
        Caret::Cameras,
        camera_tone(camera.on),
        ink,
        look,
    )
}

/// The camera's button alone, keyed `key`, without its ⌄.
pub(super) fn camera_toggle(
    camera: YourCamera,
    key: &'static str,
    ink: &StageInk,
    look: &Look,
) -> El {
    camera_button(camera.on, ink, look)
        .key(key)
        .label(strings::call_camera(camera.on))
        .on_press(|shell: &mut Shell| shell.call_camera_pressed())
}

/// A camera button on or off, without its press.
fn camera_button(on: bool, ink: &StageInk, look: &Look) -> El {
    let mark = if on { &CAMERA } else { &CAMERA_OFF };
    control(CAMERA_KEY, mark, camera_tone(on), ink, look)
}

/// The camera on is the accent; off, at rest.
fn camera_tone(on: bool) -> Tone {
    if on { Tone::On } else { Tone::Rest }
}

/// Share screen: the `ScreenCast` portal's own picker, nothing drawn before it; while you share,
/// the accent and Stop sharing. It has no key (§17.9: sharing exposes you).
fn share_control(sharing: bool, ink: &StageInk, look: &Look) -> El {
    let tone = if sharing { Tone::On } else { Tone::Rest };
    control(SHARE_KEY, &SCREEN_SHARE, tone, ink, look)
        .label(strings::call_share(sharing))
        .on_press(|shell: &mut Shell| shell.call_share_pressed())
}

/// What a control's ⌄ opens.
#[derive(Clone, Copy)]
enum Caret {
    /// The microphones and speakers (§17.6).
    Devices,
    /// The cameras.
    Cameras,
}

/// `button` with the ⌄ at its right edge (§17.2): one squircle split in two, the ⌄ opening its
/// menu below it (§17.6). It wears the button's tone, so the pair reads as one.
fn with_caret(button: El, caret: Caret, tone: Tone, ink: &StageInk, look: &Look) -> El {
    let (fill, hover, ink_colour) = tone.colours(ink, look);
    let radius = look.radius(CONTROL_RADIUS);
    let (key, label) = match caret {
        Caret::Devices => (STAGE_DEVICES_KEY, strings::call_devices()),
        Caret::Cameras => (STAGE_CAMERAS_KEY, strings::call_camera_devices()),
    };
    let menu = row()
        .key(key)
        .size(DEVICES_CARET_PT, CONTROL_PT)
        .center()
        .corners([0.0, radius, radius, 0.0])
        .fill(fill)
        .hover_fill(hover)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(move |shell: &mut Shell, tx| match caret {
            Caret::Devices => shell.open_stage_devices(tx),
            Caret::Cameras => shell.open_camera_menu(STAGE_CAMERAS_KEY.to_owned(), tx),
        })
        .child(
            icon(&CHEVRON_DOWN, DEVICES_CARET_ICON_PT)
                .color(ink_colour)
                .a11y_hidden(),
        );
    row()
        .gap(DEVICES_SPLIT_PT)
        .center_y()
        .child(button.corners([radius, 0.0, 0.0, radius]))
        .child(menu)
}

/// The call's sound: off turns the microphone off too (the SDK's rule).
fn sound_control(audio: LocalAudio, ink: &StageInk, look: &Look) -> El {
    sound_button(audio, SOUND_KEY, ink, look)
}

/// The sound's button, keyed `key`.
pub(super) fn sound_button(
    audio: LocalAudio,
    key: &'static str,
    ink: &StageInk,
    look: &Look,
) -> El {
    let on = !audio.sound_off();
    let (mark, tone) = if on {
        (&HEADPHONES, Tone::Rest)
    } else {
        (&HEADPHONES_OFF, Tone::Off)
    };
    control(key, mark, tone, ink, look)
        .label(strings::call_sound(on))
        .on_press(|shell: &mut Shell| shell.call_sound_pressed())
}

/// Leave: the one solid red, a white handset, wider than the others.
pub(super) fn leave(ink: &StageInk, look: &Look) -> El {
    row()
        .key(LEAVE_KEY)
        .size(LEAVE_WIDTH_PT, CONTROL_PT)
        .center()
        .radius(look.radius(CONTROL_RADIUS))
        .fill(ink.leave)
        .hover_fill(ink.leave_hover)
        .role("button")
        .label(strings::call_leave())
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press(|shell: &mut Shell| shell.call_leave_pressed())
        .child(icon(&LEAVE_CALL, CONTROL_ICON_PT).color(ink.on_leave))
}

/// The divider before Leave.
pub(super) fn divider(ink: &StageInk) -> El {
    el().size(CONTROL_DIVIDER_PT[0], CONTROL_DIVIDER_PT[1])
        .mx(CONTROL_DIVIDER_MARGIN_PT)
        .fill(ink.divider)
}

/// How a control reads: at rest, off where you'd expect on, or on where you'd expect off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tone {
    Rest,
    Off,
    On,
}

impl Tone {
    /// Its fill, its fill under the pointer and its icon's colour.
    pub(super) fn colours(
        self,
        ink: &StageInk,
        look: &Look,
    ) -> (rune::Color, rune::Color, rune::Color) {
        match self {
            Tone::Rest => (ink.control, ink.control_hover, ink.icon),
            Tone::Off => (ink.off, ink.off, ink.off_ink),
            Tone::On => (
                look.palette.accent,
                look.palette.accent,
                look.palette.accent_on,
            ),
        }
    }
}

/// A 40 pt squircle control with `mark`, in `tone`.
pub(super) fn control(
    key: &'static str,
    mark: &'static Icon,
    tone: Tone,
    ink: &StageInk,
    look: &Look,
) -> El {
    let (fill, hover, ink_colour) = tone.colours(ink, look);
    row()
        .key(key)
        .size(CONTROL_PT, CONTROL_PT)
        .center()
        .radius(look.radius(CONTROL_RADIUS))
        .fill(fill)
        .hover_fill(hover)
        .role("button")
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .child(icon(mark, CONTROL_ICON_PT).color(ink_colour).a11y_hidden())
}
