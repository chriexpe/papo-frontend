//! The video stage (`docs/design.md` §17.2): joined, with anyone's video on, 45 % of the
//! conversation (240 pt at least, 70 % at most), the tiles (`tiles`) and under them the controls
//! in their own 64 pt row, never over a face.

use rune::{El, col, el, row};

use super::controls::{call_controls, status};
use super::{CONTROLS_KEY, STAGE_KEY, Shown, StagePart, tiles};
use crate::call::pill::Problem;
use crate::call::shown::{Person, YourCamera};
use crate::design::{
    CONTROL_GAP_PT, Look, RADIUS_PILL, StageInk, Surfaces, VIDEO_CONTROLS_ROW_PT,
    VIDEO_STAGE_PAD_PT,
};
use crate::shell::Shell;
use crate::strings;

/// The video stage: everyone's tiles, then the controls in their own row under them.
pub(super) fn stage(
    shown: &Shown<'_>,
    people: &[Person],
    problem: Option<Problem>,
    audio: papo_sdk::LocalAudio,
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
        .child(call_controls(audio, camera, ink, look));
    el().key(STAGE_KEY)
        .w_full()
        .h(height)
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("region")
        .label(strings::call_stage_label(shown.channel, people.len()))
        .on_layout(|shell: &mut Shell, rect: [f32; 4]| {
            shell.stage_measured(StagePart::Stage, rect[2]);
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
}
