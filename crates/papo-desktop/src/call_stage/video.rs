//! The video stage (`docs/design.md` §17.2): joined, with anyone's video on, 45 % of the
//! conversation (240 pt at least, 70 % at most), the tiles (`tiles`) and under them the controls
//! in their own 64 pt row, never over a face (⌃, first among them, shrinks it to the strip), and the
//! edge under it drags to resize it (`call_stage_heights`). And
//! the stage brought into another conversation (Show the call here, §17.4).

use rune::{Cursor, Drag, El, col, el, row};

use super::controls::{call_controls, status};
use super::stage_controls::ControlsExtra;
use super::{CONTROLS_KEY, STAGE_KEY, Shown, StagePart, tiles};
use crate::call::pill::Problem;
use crate::call::shown::{Person, YourCamera};
use crate::design::{
    CONTROL_GAP_PT, FOCUS_RING_PT, Look, RADIUS_PILL, StageInk, Surfaces, VIDEO_CONTROLS_ROW_PT,
    VIDEO_STAGE_PAD_PT,
};
use crate::shell::Shell;
use crate::strings;

/// The video stage: everyone's tiles, then the controls in their own row under them.
pub(super) fn stage(
    shown: &Shown<'_>,
    people: &[Person],
    problem: Option<Problem>,
    mic: crate::call::shown::YourMic,
    camera: YourCamera,
    ink: &StageInk,
    look: &Look,
) -> El {
    let height = shown.video_height_pt;
    let room = crate::call_layout::Room {
        width_pt: shown.widths.stage.unwrap_or(0.0) - 2.0 * VIDEO_STAGE_PAD_PT,
        height_pt: height - VIDEO_STAGE_PAD_PT - VIDEO_CONTROLS_ROW_PT,
    };
    let controls = row()
        .key(CONTROLS_KEY)
        .gap(CONTROL_GAP_PT)
        .center_y()
        .children(problem.map(|problem| status(problem, look)))
        .child(call_controls(
            mic,
            camera,
            crate::call::shown::you_share(people),
            ControlsExtra {
                resize: Some(true),
                chat_hidden: Some(shown.chat_hidden),
                layout: Some(shown.layout),
                full_screen: true,
            },
            ink,
            look,
        ));
    el().key(STAGE_KEY)
        .w_full()
        .h(height)
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("region")
        .label(strings::call_stage_label(shown.channel, people.len()))
        .on_layout(|shell: &mut Shell, rect: [f32; 4]| {
            shell.stage_measured(StagePart::Stage, rect[2]);
            shell.call_stage_drawn(rect[3]);
        })
        .child(
            col()
                .w_full()
                .h_full()
                .child(
                    el().w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .px(VIDEO_STAGE_PAD_PT)
                        .pt(VIDEO_STAGE_PAD_PT)
                        .child(tiles::arrangement(shown, people, camera, room, look)),
                )
                .child(
                    row()
                        .w_full()
                        .h(VIDEO_CONTROLS_ROW_PT)
                        .center()
                        .child(controls),
                ),
        )
        .children((!shown.chat_hidden).then(|| edge(look)))
}

/// The stage's drag edge: its key and height.
const EDGE_KEY: &str = "call-stage-edge";
const EDGE_PT: f32 = 6.0;

/// The call's stage brought into another conversation (§17.4): 360 pt unless dragged, the featured picture
/// spotlit and everyone else in the column, and no controls (the pill has them).
pub(super) fn here(shown: &Shown<'_>, people: &[Person], camera: YourCamera, look: &Look) -> El {
    let room = crate::call_layout::Room {
        width_pt: shown.widths.stage.unwrap_or(0.0) - 2.0 * VIDEO_STAGE_PAD_PT,
        height_pt: shown.video_height_pt - 2.0 * VIDEO_STAGE_PAD_PT,
    };
    el().key(STAGE_KEY)
        .w_full()
        .h(shown.video_height_pt)
        .padding(VIDEO_STAGE_PAD_PT)
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("region")
        .label(strings::call_stage_label(shown.channel, people.len()))
        .on_layout(|shell: &mut Shell, rect: [f32; 4]| {
            shell.stage_measured(StagePart::Stage, rect[2]);
            shell.call_stage_drawn(rect[3]);
        })
        .child(tiles::arrangement(shown, people, camera, room, look))
        .child(edge(look))
}

/// The edge under the stage: a drag or Up/Down arrows resize it; double click, Enter or 0
/// resets it (§17.2).
fn edge(look: &Look) -> El {
    el().key(EDGE_KEY)
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(EDGE_PT)
        .cursor(Cursor::ResizeRow)
        .role("separator")
        .label(strings::call_stage_resize())
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_drag(|shell: &mut Shell, drag: &mut Drag, tx| shell.call_stage_dragged(drag, tx))
        .on_key(|shell: &mut Shell, typed, tx| shell.call_stage_edge_key(typed, tx))
}
