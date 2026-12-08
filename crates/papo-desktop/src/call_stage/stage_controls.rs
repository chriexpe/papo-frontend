//! The video stage's own controls (`docs/design.md` §17.2), first in its controls row and apart
//! from the call's: ⌃ (or the strip's ⌄), the layout's ⌄ and Full screen.
//!
//! Owns these buttons; the call's controls are `controls`'.

use rune::{El, icon, row};

use super::controls::{Tone, control};
use super::{FULL_SCREEN_KEY, LAYOUT_KEY, SHRINK_KEY};
use crate::call_arrangement::CallLayout;
use crate::call_layouts::LayoutSurface;
use crate::design::{
    CONTROL_ICON_PT, CONTROL_PT, CONTROL_RADIUS, DEVICES_CARET_ICON_PT, DEVICES_SPLIT_PT,
    FOCUS_RING_PT, Look, StageInk,
};
use crate::icons::{CHEVRON_DOWN, CHEVRON_UP, FULLSCREEN};
use crate::shell::Shell;
use crate::shell::call_layout_menu::layout_icon;
use crate::strings;
use crate::tooltip::Tooltipped;

/// What the stage's controls add to the call's own: the size toggle, the layout, Full screen
/// and Hide chat.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ControlsExtra {
    /// ⌃ (`true`: shrink the video stage to its strip) or ⌄ (`false`: grow it back).
    pub(super) resize: Option<bool>,
    /// Hide chat (`false`: the chat shows) or Show chat; on the video stage only.
    pub(super) chat_hidden: Option<bool>,
    /// The layout chosen, on its dropdown's button; on the video stage only.
    pub(super) layout: Option<CallLayout>,
    /// Full screen: the call viewer; on the video stage only.
    pub(super) full_screen: bool,
}

/// The layout's button: the chosen one's icon and a ⌄, opening the dropdown.
pub(super) fn layout_control(layout: CallLayout, ink: &StageInk, look: &Look) -> El {
    let (_, hover, ink_colour) = Tone::Rest.colours(ink, look);
    row()
        .h(CONTROL_PT)
        .px(DEVICES_SPLIT_PT * 4.0)
        .gap(DEVICES_SPLIT_PT * 2.0)
        .center_y()
        .radius(look.radius(CONTROL_RADIUS))
        .hover_fill(hover)
        .role("button")
        .label(strings::call_layout(layout))
        .tooltip::<Shell>(LAYOUT_KEY, strings::call_layout(layout), &[])
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(|shell: &mut Shell, tx| {
            shell.open_call_layout(LayoutSurface::Stage, None, LAYOUT_KEY.to_owned(), tx);
        })
        .child(
            icon(layout_icon(layout), CONTROL_ICON_PT)
                .color(ink_colour)
                .a11y_hidden(),
        )
        .child(
            icon(&CHEVRON_DOWN, DEVICES_CARET_ICON_PT)
                .color(ink_colour)
                .a11y_hidden(),
        )
}

/// The stage's ⌃, shrinking it to the strip (`shrink`), or the strip's ⌄ growing it back.
pub(super) fn resize_control(shrink: bool, ink: &StageInk, look: &Look) -> El {
    let mark = if shrink { &CHEVRON_UP } else { &CHEVRON_DOWN };
    control(SHRINK_KEY, mark, Tone::Rest, ink, look)
        .label(strings::call_shrink(shrink))
        .on_press(|shell: &mut Shell| shell.call_shrink_pressed())
}

/// The stage's own controls `extra` asks for, in their order: ⌃ or ⌄, the layout, Full screen.
pub(super) fn leading(extra: ControlsExtra, ink: &StageInk, look: &Look) -> Vec<El> {
    let resize = extra.resize.map(|shrink| resize_control(shrink, ink, look));
    let layout = extra.layout.map(|layout| layout_control(layout, ink, look));
    let full_screen = extra.full_screen.then(|| {
        control(FULL_SCREEN_KEY, &FULLSCREEN, Tone::Rest, ink, look)
            .label(strings::call_full_screen())
            .on_press_tx(|shell: &mut Shell, tx| {
                shell.call_stage_full_screen_pressed(FULL_SCREEN_KEY.to_owned(), tx);
            })
    });
    resize
        .into_iter()
        .chain(layout)
        .chain(full_screen)
        .collect()
}
