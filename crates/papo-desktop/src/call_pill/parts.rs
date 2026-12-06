//! The call pill's parts (`docs/design.md` §17.3), which the card's first row shares: the body
//! (who is talking and the call's name, or its problem, or the call icon when both went), a
//! hairline, the microphone (its strongest off state), the camera and Leave. Each set of parts is keyed by
//! its own prefix, so the pill and the card's row never share a key.
//!
//! Owns the parts' look and widths; which parts show is `call_pill`'s.

use papo_sdk::LocalAudio;
use rune::{El, LoopSpec, el, icon, row, text};

use super::button_radius;
use crate::avatar_photos::AvatarPhotos;
use crate::call::pill::{PillCall, Problem};
use crate::call::shown::{Person, YourMic};
use crate::call_presentation::Elsewhere;
use crate::design::STRIP_RING_PT;
use crate::design::{
    AVATAR_PILL_TALKER, FOCUS_RING_PT, Look, PILL_BODY_GAP_PT, PILL_BODY_PAD_PT, PILL_BUTTON_PT,
    PILL_CALL_ICON_PT, PILL_COUNT_GAP_PT, PILL_HAIRLINE_MARGIN_PT, PILL_HAIRLINE_PT,
    PILL_TALKER_GAP_PT, PILL_TALKER_RING_PT, SPINNER_PERIOD_S, StageInk, TYPE_BODY_STRONG,
    TYPE_HINT,
};
use crate::icons::{
    CAMERA, CAMERA_OFF, HEADPHONES_OFF, JUMP, LEAVE_CALL, MIC, MIC_OFF, SPEAKER, SPINNER,
};
use crate::person_avatar::person_avatar;
use crate::shell::Shell;
use crate::strings;

/// Which of the pill's parts show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "which parts show, each on its own as the pill sheds, not a mode"
)]
pub(crate) struct Parts {
    /// Who is talking.
    pub(crate) talkers: bool,
    /// The call's name, or its problem.
    pub(crate) name: bool,
    /// Go to the call and the layout picker.
    pub(crate) views: bool,
    /// The hairline, the microphone, the camera and Leave.
    pub(crate) controls: bool,
}

impl Parts {
    /// Everything.
    pub(crate) const ALL: Parts = Parts {
        talkers: true,
        name: true,
        views: true,
        controls: true,
    };

    /// What these parts leave out: what the card's first row holds under a collapsed pill.
    pub(crate) fn rest(self) -> Parts {
        Parts {
            talkers: !self.talkers,
            name: !self.name,
            views: !self.views,
            controls: !self.controls,
        }
    }
}

/// The name slot's text: the call's problem, else its name.
pub(crate) fn name_slot(call: &PillCall, channel: &str) -> String {
    match call.problem {
        Some(Problem::Connecting) => strings::call_connecting().to_owned(),
        Some(Problem::Reconnecting) => strings::call_reconnecting().to_owned(),
        Some(Problem::Weak) => strings::call_weak().to_owned(),
        None => channel.to_owned(),
    }
}

/// The count after the call's name (§17.12): everyone in it, you included; none while a
/// problem takes the name's place.
pub(crate) fn slot_count(call: &PillCall) -> Option<usize> {
    call.problem.is_none().then_some(call.people)
}

/// The body's width showing `parts`, its name slot `slot_pt` wide.
pub(super) fn body_pt(call: &PillCall, parts: Parts, slot_pt: f32) -> f32 {
    let name = if parts.name { slot_pt } else { 0.0 };
    // A problem's line replaces the talkers; only a ringed one has an icon before it.
    let lead = if call.problem.is_some_and(Problem::ringed) {
        PILL_CALL_ICON_PT
    } else if call.problem.is_none() && parts.talkers {
        talkers_pt(call.talkers.len())
    } else {
        0.0
    };
    let inner = match (lead > 0.0, name > 0.0) {
        (true, true) => lead + PILL_BODY_GAP_PT + name,
        (true, false) => lead,
        (false, true) => name,
        // Both went: the call icon stands for the body.
        (false, false) => PILL_CALL_ICON_PT,
    };
    2.0 * PILL_BODY_PAD_PT + inner
}

/// `count` talkers side by side.
fn talkers_pt(count: usize) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "three at most")]
    let count = count as f32;
    if count == 0.0 {
        return 0.0;
    }
    count * AVATAR_PILL_TALKER.side_pt + (count - 1.0) * PILL_TALKER_GAP_PT
}

/// The row of `call`'s `parts`, their keys under `prefix`: the body (which opens and folds the
/// card, `expanded` while it is open), then the hairline, the microphone and Leave.
pub(crate) fn call_row(
    call: &PillCall,
    parts: Parts,
    prefix: &str,
    channel: &str,
    expanded: bool,
    photos: &AvatarPhotos,
    look: &Look,
) -> Vec<El> {
    let mut children = vec![body(call, parts, prefix, channel, expanded, photos, look)];
    if parts.views {
        children.extend(views(call, prefix, PILL_BUTTON_PT, look));
    }
    if parts.controls {
        children.push(hairline(look));
        children.push(mic(call.mic, prefix, PILL_BUTTON_PT, look));
        children.push(camera(call.camera_on, prefix, PILL_BUTTON_PT, look));
        children.push(leave(call, prefix, PILL_BUTTON_PT, look));
    }
    children
}

/// The body: a button that opens the card.
fn body(
    call: &PillCall,
    parts: Parts,
    prefix: &str,
    channel: &str,
    expanded: bool,
    photos: &AvatarPhotos,
    look: &Look,
) -> El {
    let mut inner: Vec<El> = Vec::new();
    if let Some(problem) = call.problem.filter(|problem| problem.ringed()) {
        inner.push(
            icon(&SPINNER, PILL_CALL_ICON_PT)
                .color(problem_colour(problem, look))
                .looping(LoopSpec::rotation(SPINNER_PERIOD_S))
                .a11y_hidden(),
        );
    } else if call.problem.is_none() && parts.talkers && !call.talkers.is_empty() {
        inner.push(
            row().gap(PILL_TALKER_GAP_PT).center_y().children(
                call.talkers
                    .iter()
                    .map(|person| talker(call, person, photos, look)),
            ),
        );
    }
    if parts.name {
        let colour = call.problem.map_or(look.palette.text_primary, |problem| {
            problem_colour(problem, look)
        });
        let measured = super::slot_key(call, channel, look);
        // The name and its count shed together, so they are measured as one slot.
        inner.push(
            row()
                .gap(PILL_COUNT_GAP_PT)
                .center_y()
                .a11y_hidden()
                .child(
                    text(name_slot(call, channel))
                        .font(look.font(TYPE_BODY_STRONG))
                        .color(colour)
                        .max_lines(1),
                )
                .children(slot_count(call).map(|count| {
                    text(count.to_string())
                        .font(look.font(TYPE_HINT))
                        .color(look.palette.text_muted)
                        .max_lines(1)
                }))
                .on_layout(move |shell: &mut Shell, rect: [f32; 4]| {
                    shell.call_slot_measured(&measured, rect[2]);
                }),
        );
    }
    if inner.is_empty() {
        inner.push(call_mark(call, look));
    }
    row()
        .key(format!("{prefix}-body"))
        .h(PILL_BUTTON_PT)
        .px(PILL_BODY_PAD_PT)
        .gap(PILL_BODY_GAP_PT)
        .center_y()
        .radius(button_radius(look))
        .hover(look.on_pill(look.palette.surface_pill_hover))
        .role("button")
        .label(strings::call_details())
        .expanded(expanded)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(|shell: &mut Shell, tx| shell.call_pill_body_pressed(tx))
        .children(inner)
}

/// "Connecting…" in the secondary text, "Reconnecting…" and "Weak connection" in `warning`.
/// A problem's colour: under way in `text.secondary`, a warning in `warning`.
pub(crate) fn problem_colour(problem: Problem, look: &Look) -> rune::Color {
    match problem {
        Problem::Connecting => look.palette.text_secondary,
        Problem::Reconnecting | Problem::Weak => look.palette.warning,
    }
}

/// A talker: their 22 pt avatar, ringed while they talk now.
fn talker(call: &PillCall, person: &Person, photos: &AvatarPhotos, look: &Look) -> El {
    let name = person.name.as_deref().unwrap_or(strings::someone());
    let mut avatar = el()
        .size(AVATAR_PILL_TALKER.side_pt, AVATAR_PILL_TALKER.side_pt)
        .radius(look.radius(AVATAR_PILL_TALKER.radius))
        .child(person_avatar(
            name,
            photos.user(call.account, person.user),
            AVATAR_PILL_TALKER,
            None,
            look.palette.surface_pill,
            look,
        ));
    if person.talking {
        avatar = avatar.outline(
            PILL_TALKER_RING_PT,
            PILL_TALKER_RING_PT,
            look.palette.call_speaking,
        );
    }
    avatar
}

/// The call icon: `speaker`, tinted `danger` while your microphone is off.
pub(super) fn call_mark(call: &PillCall, look: &Look) -> El {
    let colour = if call.mic.audio.mic_muted() {
        look.palette.danger
    } else {
        look.palette.text_secondary
    };
    icon(&SPEAKER, PILL_CALL_ICON_PT)
        .color(colour)
        .a11y_hidden()
}

/// The hairline before the controls.
pub(super) fn hairline(look: &Look) -> El {
    el().size(PILL_HAIRLINE_PT[0], PILL_HAIRLINE_PT[1])
        .mx(PILL_HAIRLINE_MARGIN_PT)
        .fill(look.palette.line_strong)
        .a11y_hidden()
}

/// A `side_pt` button on a call pill (28 pt floating, 24 pt above the account), in the header
/// buttons' tones.
pub(super) fn pill_button(key: impl Into<String>, side_pt: f32, look: &Look) -> El {
    row()
        .key(key.into())
        .size(side_pt, side_pt)
        .center()
        .radius(button_radius(look) * side_pt / PILL_BUTTON_PT)
        .hover(look.on_pill(look.palette.surface_pill_hover))
        .role("button")
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
}

/// The microphone, showing the strongest off state: sound off beats mic off, both in washed
/// `danger`. A press turns it on or off (on again restores the sound too).
pub(super) fn mic(mic: YourMic, prefix: &str, side_pt: f32, look: &Look) -> El {
    let ink = StageInk::of(look);
    let audio = mic.audio;
    let (mark, off) = match audio {
        LocalAudio::SoundOff { .. } => (&HEADPHONES_OFF, true),
        audio if audio.mic_muted() => (&MIC_OFF, true),
        _ => (&MIC, false),
    };
    let mut button = pill_button(format!("{prefix}-mic"), side_pt, look)
        .label(strings::call_mic(!audio.mic_muted()))
        .on_press(|shell: &mut Shell| shell.call_mic_pressed());
    let colour = if off {
        button = button.fill(ink.off).hover_fill(ink.off);
        ink.off_ink
    } else {
        ink.icon
    };
    // While push to talk sends it, the speaking ring (Christian, 2026-12-02).
    if mic.pushing {
        button = button.outline(STRIP_RING_PT, STRIP_RING_PT, look.palette.call_speaking);
    }
    button.child(icon(mark, PILL_CALL_ICON_PT).color(colour).a11y_hidden())
}

/// Go to the call (`jump`), then the layout picker: the stage's
/// chosen layout's icon, the accent while the call shows here or as picture in picture; it
/// always opens its dropdown (the layouts, Picture in picture, Hide the call) (Christian,
/// 2026-12-02).
pub(super) fn views(call: &PillCall, prefix: &str, side_pt: f32, look: &Look) -> Vec<El> {
    // There is no pill in the call's own channel: Go to the call always has somewhere to go.
    let go = view_button(format!("{prefix}-go"), &JUMP, false, side_pt, look)
        .label(strings::call_go_to_call())
        .on_press_tx(|shell: &mut Shell, tx| shell.call_card_go_pressed(tx));
    let mark = crate::shell::call_layout_menu::layout_icon(call.stage_layout);
    let on = call.elsewhere != Elsewhere::Pill;
    let key = format!("{prefix}-view");
    let trigger = key.clone();
    let view = view_button(key, mark, on, side_pt, look)
        .label(strings::call_view_menu())
        .on_press_tx(move |shell: &mut Shell, tx| {
            shell.open_call_view_menu(trigger.clone(), tx);
        });
    vec![go, view]
}

/// A pill button with `mark`, the accent while `on`.
fn view_button(key: String, mark: &'static rune::Icon, on: bool, side_pt: f32, look: &Look) -> El {
    let button = pill_button(key, side_pt, look);
    if on {
        button
            .fill(look.palette.accent)
            .hover_fill(look.palette.accent)
            .child(
                icon(mark, PILL_CALL_ICON_PT)
                    .color(look.palette.accent_on)
                    .a11y_hidden(),
            )
    } else {
        button.child(
            icon(mark, PILL_CALL_ICON_PT)
                .color(StageInk::of(look).icon)
                .a11y_hidden(),
        )
    }
}

/// The camera: the accent while on, at rest while off. A press turns it off, or on once it may
/// be opened (`shell/call_camera.rs`).
pub(super) fn camera(on: bool, prefix: &str, side_pt: f32, look: &Look) -> El {
    let ink = StageInk::of(look);
    let mut button = pill_button(format!("{prefix}-camera"), side_pt, look)
        .label(strings::call_camera(on))
        .on_press(|shell: &mut Shell| shell.call_camera_pressed());
    let (mark, colour) = if on {
        button = button
            .fill(look.palette.accent)
            .hover_fill(look.palette.accent);
        (&CAMERA, look.palette.accent_on)
    } else {
        (&CAMERA_OFF, ink.icon)
    };
    button.child(icon(mark, PILL_CALL_ICON_PT).color(colour).a11y_hidden())
}

/// Leave: the red handset. It never asks (§17.3).
pub(super) fn leave(call: &PillCall, prefix: &str, side_pt: f32, look: &Look) -> El {
    let (account, channel) = (call.account, call.channel);
    pill_button(format!("{prefix}-leave"), side_pt, look)
        .label(strings::call_leave())
        .on_press(move |shell: &mut Shell| shell.call_pill_leave_pressed(account, channel))
        .child(
            icon(&LEAVE_CALL, PILL_CALL_ICON_PT)
                .color(look.palette.danger)
                .a11y_hidden(),
        )
}
