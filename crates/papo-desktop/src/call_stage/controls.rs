//! The stage's controls (`docs/design.md` §17.2): 40 pt squircles, white at 10 % at rest; off
//! where you'd expect on (microphone, sound) in washed `danger`; Leave the one solid red; Join
//! in the accent, after the microphone you arrive with; the microphone's ⌄ for the devices; the
//! ring and "Connecting…" before them until the call answers. Each press goes to the shell
//! (`shell/calls.rs`, `shell/device_menu.rs`).

use papo_sdk::LocalAudio;
use rune::{El, Icon, LoopSpec, el, icon, row, text};

use super::{JOIN_KEY, LEAVE_KEY, MIC_KEY, SOUND_KEY};
use crate::call::shown::JoinControls;
use crate::design::{
    CONTROL_DIVIDER_MARGIN_PT, CONTROL_DIVIDER_PT, CONTROL_GAP_PT, CONTROL_ICON_PT, CONTROL_PT,
    CONTROL_RADIUS, DEVICES_CARET_ICON_PT, DEVICES_CARET_PT, DEVICES_SPLIT_PT, FOCUS_RING_PT,
    JOIN_PAD_PT, LEAVE_WIDTH_PT, Look, ROW_ICON_PT, SPACE_MD, SPACE_SM, SPINNER_PERIOD_S, StageInk,
    TYPE_BODY_STRONG, TYPE_SMALL,
};
use crate::icons::{CHEVRON_DOWN, HEADPHONES, HEADPHONES_OFF, LEAVE_CALL, MIC, MIC_OFF, SPINNER};
use crate::shell::Shell;
use crate::shell::device_menu::STAGE_DEVICES_KEY;
use crate::strings;

/// The ring and "Connecting…", before the controls until the call answers.
pub(super) fn connecting(look: &Look) -> El {
    row()
        .gap(look.space(SPACE_MD))
        .mr(look.space(SPACE_SM))
        .center_y()
        .role("status")
        .child(
            icon(&SPINNER, ROW_ICON_PT)
                .color(look.palette.text_secondary)
                .looping(LoopSpec::rotation(SPINNER_PERIOD_S))
                .a11y_hidden(),
        )
        .child(
            text(strings::call_connecting())
                .font(look.font(TYPE_SMALL))
                .color(look.palette.text_secondary),
        )
}

/// Before Join: the microphone you arrive with, then Join.
pub(super) fn join_controls(join: JoinControls, ink: &StageInk, look: &Look) -> El {
    let (mark, off) = if join.mic_on {
        (&MIC, false)
    } else {
        (&MIC_OFF, true)
    };
    let mic = control(MIC_KEY, mark, off, ink, look)
        .label(strings::call_join_mic(join.mic_on))
        .on_press(|shell: &mut Shell| shell.call_join_mic_pressed());
    let mic = with_devices(mic, off, ink, look);
    let join_button = row()
        .key(JOIN_KEY)
        .h(CONTROL_PT)
        .px(JOIN_PAD_PT)
        .center()
        .radius(look.radius(CONTROL_RADIUS))
        .fill(look.palette.accent)
        .hover(ink.join_hover)
        .role("button")
        .label(strings::call_join_label(join.mic_on))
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
        .child(join_button)
}

/// The call's microphone: off (`danger` washed) while muted or while sound is off, the
/// strongest off state.
pub(super) fn mic_control(audio: LocalAudio, ink: &StageInk, look: &Look) -> El {
    let on = !audio.mic_muted();
    let mark = if on { &MIC } else { &MIC_OFF };
    let mic = control(MIC_KEY, mark, !on, ink, look)
        .label(strings::call_mic(on))
        .on_press(|shell: &mut Shell| shell.call_mic_pressed());
    with_devices(mic, !on, ink, look)
}

/// `mic` with the ⌄ at its right edge (§17.2): one squircle split in two, the ⌄ opening the
/// devices menu below it (§17.6). It wears the microphone's state, so the pair reads as one.
fn with_devices(mic: El, off: bool, ink: &StageInk, look: &Look) -> El {
    let (fill, hover, ink_colour) = if off {
        (ink.off, ink.off, ink.off_ink)
    } else {
        (ink.control, ink.control_hover, ink.icon)
    };
    let radius = look.radius(CONTROL_RADIUS);
    let devices = row()
        .key(STAGE_DEVICES_KEY)
        .size(DEVICES_CARET_PT, CONTROL_PT)
        .center()
        .corners([0.0, radius, radius, 0.0])
        .fill(fill)
        .hover_fill(hover)
        .role("button")
        .label(strings::call_devices())
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(|shell: &mut Shell, tx| shell.open_stage_devices(tx))
        .child(
            icon(&CHEVRON_DOWN, DEVICES_CARET_ICON_PT)
                .color(ink_colour)
                .a11y_hidden(),
        );
    row()
        .gap(DEVICES_SPLIT_PT)
        .center_y()
        .child(mic.corners([radius, 0.0, 0.0, radius]))
        .child(devices)
}

/// The call's sound: off turns the microphone off too (the SDK's rule).
pub(super) fn sound_control(audio: LocalAudio, ink: &StageInk, look: &Look) -> El {
    let on = !audio.sound_off();
    let mark = if on { &HEADPHONES } else { &HEADPHONES_OFF };
    control(SOUND_KEY, mark, !on, ink, look)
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

/// A 40 pt squircle control with `mark`: white at 10 % at rest, `danger` washed when `off`.
fn control(key: &'static str, mark: &'static Icon, off: bool, ink: &StageInk, look: &Look) -> El {
    let (fill, hover, ink_colour) = if off {
        (ink.off, ink.off, ink.off_ink)
    } else {
        (ink.control, ink.control_hover, ink.icon)
    };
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
