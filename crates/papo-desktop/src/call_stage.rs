//! A call channel's stage (`docs/design.md` §17.2): the room at the top of its conversation, one
//! gap under the header pills and 8 pt in from its sides, only as big as what it shows. Nobody
//! there: 64 pt, "Nobody's in the call" and the join controls. People there, or you in a
//! voice-only call: the 112 pt strip of their avatars, then what to say and the controls.
//!
//! Joined, with anyone's video on: the video stage (`video`). The strip's avatars are `strip`'s.
//!
//! A glass panel like the header pills, in the theme's tokens (Christian, 2026-11-30: one
//! surface family for the stage, the call pill and the call's video). Share screen comes with
//! slice C, left out until then rather than greyed.
//!
//! Owns the stage's look, its controls' presses and what assistive technology hears; what it
//! shows is `call::shown`'s.

use papo_sdk::AccountId;
use rune::{El, col, el, icon, row, text};

use crate::avatar_photos::AvatarPhotos;
use crate::call::Setback;
use crate::call::shown::{JoinControls, Person, Stage};
use crate::call_videos::CallVideos;
use crate::design::Surfaces;
use crate::design::{
    CONTROL_GAP_PT, Look, RADIUS_PILL, ROW_ICON_PT, SPACE_LG, STAGE_EMPTY_HEIGHT_PT,
    STAGE_MARK_RADIUS, STAGE_MARK_TILE_PT, STAGE_PAD_PT, STAGE_STRIP_HEIGHT_PT, StageInk,
    TYPE_BODY_STRONG, TYPE_CAPTION,
};
use crate::icons::SPEAKER;
use crate::shell::Shell;
use crate::strings;

mod arrangement;
pub(crate) mod avatar_row;
mod controls;
mod name_chip;
mod stage_controls;
pub(crate) mod strip;
mod tile_buttons;
pub(crate) mod tiles;
pub(crate) mod video;
pub(crate) mod viewer;
pub(crate) mod voice_room;
pub(crate) mod your_share;

use controls::{call_controls, connecting, join_controls, leave, status};
use stage_controls::ControlsExtra;
use strip::strip_row;

/// The stage's element key.
pub(crate) const STAGE_KEY: &str = "call-stage";
/// Join's element key.
pub(crate) const JOIN_KEY: &str = "call-join";
/// The microphone control's key (before Join: how you arrive).
pub(crate) const MIC_KEY: &str = "call-mic";
/// The sound control's key.
pub(crate) const SOUND_KEY: &str = "call-sound";
/// The camera control's key (before Join: how you arrive).
pub(crate) const CAMERA_KEY: &str = "call-camera";
/// Share screen's key (Stop sharing while you share).
pub(crate) const SHARE_KEY: &str = "call-share";
/// Hide chat's key (the video stage's).
pub(crate) const CHAT_KEY: &str = "call-chat";
/// The stage's Full screen.
pub(crate) const FULL_SCREEN_KEY: &str = "call-full-screen";
/// The stage's layout button.
pub(crate) const LAYOUT_KEY: &str = "call-layout";
/// The video stage's shrink, and the strip's way back to it.
pub(crate) const SHRINK_KEY: &str = "call-shrink";
/// Leave's key.
pub(crate) const LEAVE_KEY: &str = "call-leave";
/// The stage's controls: a call's notices sit one gap above them (§17.6).
pub(crate) const CONTROLS_KEY: &str = "call-controls";

/// What the stage of one channel draws.
pub(crate) struct Shown<'a> {
    pub(crate) stage: &'a Stage,
    /// The account the channel is seen from: whose photos the avatars show.
    pub(crate) account: AccountId,
    /// The channel's name, for the stage's spoken name.
    pub(crate) channel: &'a str,
    pub(crate) photos: &'a AvatarPhotos,
    /// The stage's parts as last laid out: how many avatars fit, how wide the tiles' room is.
    pub(crate) widths: StageWidths,
    /// The call's presenters, for the tiles' pictures.
    pub(crate) videos: &'a CallVideos,
    /// How tall the video stage is, from the conversation's height.
    pub(crate) video_height_pt: f32,
    /// Who is where, as last placed (`call_places`); none before the first placement, or
    /// where nothing is placed (the strip).
    pub(crate) placement: Option<&'a crate::call_places::Placement>,
    /// Who shows on the strip, and in the voice call's room of avatars, as last placed.
    pub(crate) strip: Option<&'a crate::call_places::PeoplePlacement>,
    pub(crate) voice: Option<&'a crate::call_places::PeoplePlacement>,
    /// Where the stage is drawn.
    pub(crate) place: StagePlace,
    /// How a spotlight arranges everyone else (`call_arrangement`).
    pub(crate) layout: crate::call_arrangement::CallLayout,
    /// The video stage is shrunk to its strip.
    pub(crate) shrunk: bool,
    /// The voice-only stage is grown into its room of avatars.
    pub(crate) voice_grown: bool,
    /// The chat is hidden: the video stage takes the conversation.
    pub(crate) chat_hidden: bool,
}

/// Where a call's stage is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StagePlace {
    /// In its call channel, under the header pills.
    Channel,
    /// Brought into another conversation (Show the call here): no controls, 360 pt with video
    /// unless dragged, the strip without.
    Here,
    /// The call viewer's Grid, over the stage: its tiles keyed apart from the stage's, and a
    /// press shows the tile there alone.
    Viewer,
}

/// What the stage's parts measured at the last layout, in points; none before the first.
/// None of them depends on how many avatars show, so the count they give holds still.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct StageWidths {
    /// The whole stage.
    pub(crate) stage: Option<f32>,
    /// The line beside the avatars ("{n} in the call").
    pub(crate) line: Option<f32>,
    /// The controls at the end.
    pub(crate) controls: Option<f32>,
}

/// A measured part of the stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StagePart {
    Stage,
    Line,
    Controls,
}

/// How the stage is drawn beyond what it shows: brought here, shrunk to its strip (video), or
/// grown into its room of avatars (voice).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StageState {
    pub(crate) here: bool,
    pub(crate) shrunk: bool,
    pub(crate) voice_grown: bool,
}

/// The strip `stage` shows, if it shows one (none with nobody there, as the video stage or as
/// a voice call's room of avatars): its people, and whether the line ("{n} in the call") and
/// controls sit beside them.
pub(crate) fn strip_of(stage: &Stage, drawn: StageState) -> Option<(&[Person], bool, bool)> {
    match stage {
        Stage::Outside { people, join, .. } if !people.is_empty() => {
            Some((people, true, join.is_some()))
        }
        Stage::Outside { .. } => None,
        Stage::Joining { people } => Some((people, false, true)),
        Stage::Inside { .. } if stage.has_video() && !drawn.shrunk => None,
        Stage::Inside { .. } if !stage.has_video() && drawn.voice_grown && !drawn.here => None,
        Stage::Inside { people, .. } => Some((people, false, !drawn.here)),
    }
}

/// How many avatar columns the strip of `stage` has with its parts as last measured.
pub(crate) fn strip_fits(stage: &Stage, drawn: StageState, widths: StageWidths) -> Option<usize> {
    let (people, line, controls) = strip_of(stage, drawn)?;
    Some(strip::fitting(widths, people.len(), line, controls))
}

/// The stage.
pub(crate) fn view(shown: &Shown<'_>, look: &Look) -> El {
    let ink = StageInk::of(look);
    if let Stage::Inside {
        people,
        problem,
        mic,
        camera,
        ..
    } = shown.stage
    {
        let here = shown.place == StagePlace::Here;
        match (here, shown.stage.has_video() && !shown.shrunk) {
            (true, true) => return video::here(shown, people, *camera, look),
            (true, false) => {
                return el()
                    .key(STAGE_KEY)
                    .w_full()
                    .h(STAGE_STRIP_HEIGHT_PT)
                    .radius(look.radius(RADIUS_PILL))
                    .pill_surface(look)
                    .role("region")
                    .label(strings::call_stage_label(shown.channel, people.len()))
                    .child(strip_row(shown, people, None, None, &ink, look));
            }
            (false, true) => {
                return video::stage(shown, people, *problem, *mic, *camera, &ink, look);
            }
            (false, false) if shown.voice_grown && !shown.stage.has_video() => {
                return voice_room::stage(shown, people, *problem, *mic, *camera, &ink, look);
            }
            (false, false) => {}
        }
    }
    let (people, height) = match shown.stage {
        Stage::Outside { people, .. } if people.is_empty() => (people, STAGE_EMPTY_HEIGHT_PT),
        Stage::Outside { people, .. }
        | Stage::Joining { people }
        | Stage::Inside { people, .. } => (people, STAGE_STRIP_HEIGHT_PT),
    };
    let body = match shown.stage {
        Stage::Outside {
            people,
            join,
            setback,
        } if people.is_empty() => nobody(*join, *setback, &ink, look),
        Stage::Outside {
            people,
            join,
            setback,
        } => {
            let room = room_line(strings::call_count(people.len()), *setback, look);
            let controls = join.map(|join| join_controls(join, &ink, look));
            strip_row(shown, people, Some(room), controls, &ink, look)
        }
        Stage::Joining { people } => {
            let controls = row()
                .gap(CONTROL_GAP_PT)
                .center_y()
                .child(connecting(look))
                .child(leave(&ink, look));
            strip_row(shown, people, None, Some(controls), &ink, look)
        }
        Stage::Inside {
            people,
            problem,
            mic,
            camera,
            ..
        } => {
            let controls = row()
                .gap(CONTROL_GAP_PT)
                .center_y()
                .children(problem.map(|problem| status(problem, look)))
                .child(call_controls(
                    *mic,
                    *camera,
                    crate::call::shown::you_share(people),
                    ControlsExtra {
                        // ⌄: grow the video stage back, or a voice call's into its room.
                        resize: (shown.shrunk || !shown.stage.has_video()).then_some(false),
                        chat_hidden: None,
                        layout: None,
                        full_screen: false,
                    },
                    &ink,
                    look,
                ));
            strip_row(shown, people, None, Some(controls), &ink, look)
        }
    };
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
        .child(body)
}

/// Nobody in the call: the speaker mark, the two lines, the join controls.
fn nobody(join: Option<JoinControls>, setback: Option<Setback>, ink: &StageInk, look: &Look) -> El {
    let mark = el()
        .size(STAGE_MARK_TILE_PT, STAGE_MARK_TILE_PT)
        .radius(look.radius(STAGE_MARK_RADIUS))
        .fill(ink.tile)
        .center()
        .a11y_hidden()
        .child(icon(&SPEAKER, ROW_ICON_PT).color(look.palette.text_secondary));
    // "Join to start it" only where Join is: without it, what is said is the setback, if any.
    let sub = match (setback, join) {
        (Some(setback), _) => Some(setback_text(setback, look)),
        (None, Some(_)) => Some(
            text(strings::call_nobody_sub())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted)
                .max_lines(1),
        ),
        (None, None) => None,
    };
    let lines = col()
        .min_w(0.0)
        .shrink()
        .child(
            text(strings::call_nobody())
                .font(look.font(TYPE_BODY_STRONG))
                .color(look.palette.text_primary)
                .max_lines(1),
        )
        .children(sub);
    row()
        .w_full()
        .h_full()
        .px(STAGE_PAD_PT)
        .gap(look.space(SPACE_LG))
        .center_y()
        .child(mark)
        .child(lines)
        .child(el().grow(1.0))
        .children(join.map(|join| join_controls(join, ink, look)))
}

/// Beside the avatars when you're not in the call: "{n} in the call", and under it what
/// didn't work, if something didn't.
fn room_line(count: String, setback: Option<Setback>, look: &Look) -> El {
    col()
        .min_w(0.0)
        .shrink()
        .child(
            text(count)
                .font(look.font(TYPE_BODY_STRONG))
                .color(look.palette.text_primary)
                .max_lines(1),
        )
        .children(setback.map(|setback| setback_text(setback, look)))
}

/// What went wrong, in a caption: a failure ("Couldn't connect", a lost connection) in
/// `danger`, the others in `text.secondary`.
fn setback_text(setback: Setback, look: &Look) -> El {
    let colour = if setback.failed() {
        look.palette.danger
    } else {
        look.palette.text_secondary
    };
    text(strings::call_setback(setback))
        .font(look.font(TYPE_CAPTION))
        .color(colour)
        .max_lines(1)
        .role("status")
}
