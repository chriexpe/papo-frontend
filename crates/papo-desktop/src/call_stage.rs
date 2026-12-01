//! A call channel's stage (`docs/design.md` §17.2): the room at the top of its conversation, one
//! gap under the header pills and 8 pt in from its sides, only as big as what it shows. Nobody
//! there: 64 pt, "Nobody's in the call" and the join controls. People there, or you in a
//! voice-only call: the 112 pt strip of their avatars, then what to say and the controls.
//!
//! Joined, with anyone's video on: the video stage, 45 % of the conversation (240 pt at least,
//! 70 % at most), its tiles (`tiles`) and under them the controls in their own 64 pt row, never
//! over a face.
//!
//! A glass panel like the header pills, in the theme's tokens (Christian, 2026-11-30: one
//! surface family for the stage, the call pill and the call's video). Share screen, Hide chat,
//! shrinking and the stage's drag come with their slices (B4.2, B4.3, C), left out until then
//! rather than greyed.
//!
//! Owns the stage's look, its controls' presses and what assistive technology hears; what it
//! shows is `call::shown`'s.

use papo_sdk::AccountId;
use rune::{El, col, el, icon, row, text};

use crate::avatar_photos::AvatarPhotos;
use crate::call::Setback;
use crate::call::shown::{JoinControls, Person, PersonAudio, Stage, YourCamera};
use crate::call_videos::CallVideos;
use crate::design::Surfaces;
use crate::design::{
    AVATAR_STRIP, CONTROL_GAP_PT, Look, RADIUS_PILL, ROW_ICON_PT, SPACE_LG, STAGE_EMPTY_HEIGHT_PT,
    STAGE_MARK_RADIUS, STAGE_MARK_TILE_PT, STAGE_PAD_PT, STAGE_STRIP_HEIGHT_PT, STRIP_COLUMN_PT,
    STRIP_GAP_PT, STRIP_NAME_GAP_PT, STRIP_RING_PT, STRIP_RING_REACH_PT, StageInk,
    TYPE_BODY_STRONG, TYPE_CAPTION, VIDEO_CONTROLS_ROW_PT, VIDEO_STAGE_PAD_PT,
};
use crate::icons::{MIC_OFF, SPEAKER};
use crate::person_avatar::person_avatar;
use crate::shell::Shell;
use crate::strings;

mod controls;
mod tiles;

use controls::{call_controls, connecting, join_controls, leave};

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

/// The stage.
pub(crate) fn view(shown: &Shown<'_>, look: &Look) -> El {
    let ink = StageInk::of(look);
    if let Stage::Inside {
        people,
        connecting: waiting,
        audio,
        camera,
    } = shown.stage
        && shown.stage.has_video()
    {
        return video_stage(shown, people, *waiting, *audio, *camera, &ink, look);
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
            connecting: waiting,
            audio,
            camera,
        } => {
            let controls = row()
                .gap(CONTROL_GAP_PT)
                .center_y()
                .children(waiting.then(|| connecting(look)))
                .child(call_controls(*audio, *camera, &ink, look));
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

/// The video stage: everyone's tiles, then the controls in their own row under them.
fn video_stage(
    shown: &Shown<'_>,
    people: &[Person],
    waiting: bool,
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
        .children(waiting.then(|| connecting(look)))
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
                        .child(tiles::grid(shown, people, camera, room, look)),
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

/// The strip: the avatars, then `room` (what is said beside them), then `controls` at the end.
fn strip_row(
    shown: &Shown<'_>,
    people: &[Person],
    room: Option<El>,
    controls: Option<El>,
    ink: &StageInk,
    look: &Look,
) -> El {
    let fit = fitting(
        shown.widths,
        people.len(),
        room.is_some(),
        controls.is_some(),
    );
    // It gives way before the controls do: shrunk and clipped until the next layout says how
    // many avatars fit.
    let mut strip = row()
        .key("call-strip")
        .gap(STRIP_GAP_PT)
        .center_y()
        .shrink()
        .min_w(0.0)
        // Room inside the clip for the talking ring, which sits outside the avatar.
        .padding(STRIP_RING_REACH_PT)
        .clip_rounded(0.0)
        .role("list");
    let shown_people = if people.len() > fit {
        fit.saturating_sub(1)
    } else {
        people.len()
    };
    for person in &people[..shown_people] {
        strip = strip.child(strip_person(shown, person, ink, look));
    }
    if people.len() > shown_people {
        strip = strip.child(more(people.len() - shown_people, ink, look));
    }
    row()
        .w_full()
        .h_full()
        .px(STAGE_PAD_PT - STRIP_RING_REACH_PT)
        .gap(STRIP_GAP_PT)
        .center_y()
        .child(strip)
        .children(room.map(|room| measured(room, StagePart::Line)))
        .child(el().grow(1.0))
        .children(
            controls.map(|controls| measured(controls.key(CONTROLS_KEY), StagePart::Controls)),
        )
}

/// `part`, reporting its width to the shell at each layout.
fn measured(part: El, which: StagePart) -> El {
    part.on_layout(move |shell: &mut Shell, rect: [f32; 4]| shell.stage_measured(which, rect[2]))
}

/// How many avatar columns fit beside the `line` and the `controls` the strip shows, as last
/// measured (all of them before the stage's first layout).
fn fitting(widths: StageWidths, people: usize, line: bool, controls: bool) -> usize {
    let Some(stage_pt) = widths.stage else {
        return people;
    };
    let part = |shown: bool, width: Option<f32>| {
        if shown {
            width.unwrap_or(0.0) + STRIP_GAP_PT
        } else {
            0.0
        }
    };
    // The strip, the line, the spacer and the controls sit a gap apart.
    let room_pt = stage_pt
        - 2.0 * STAGE_PAD_PT
        - part(line, widths.line)
        - part(controls, widths.controls)
        - STRIP_GAP_PT;
    let column_pt = STRIP_COLUMN_PT + STRIP_GAP_PT;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small count of whole columns, floored at one"
    )]
    let fits = ((room_pt + STRIP_GAP_PT) / column_pt).floor().max(1.0) as usize;
    fits.min(people)
}

/// One person on the strip: their avatar, ringed while they talk, their one badge (microphone
/// off, else sound off), and their name under it ("You" for you).
fn strip_person(shown: &Shown<'_>, person: &Person, ink: &StageInk, look: &Look) -> El {
    // The avatar is theirs (your own initial or photo); the caption says "You" for you.
    let own_name = person.name.as_deref().unwrap_or(strings::someone());
    let name = if person.you {
        strings::call_you()
    } else {
        own_name
    };
    let photo = shown.photos.user(shown.account, person.user);
    let mut avatar = el()
        .size(AVATAR_STRIP.side_pt, AVATAR_STRIP.side_pt)
        .radius(look.radius(AVATAR_STRIP.radius))
        .child(person_avatar(
            own_name,
            photo,
            AVATAR_STRIP,
            None,
            ink.badge,
            look,
        ));
    if person.talking {
        avatar = avatar.outline(STRIP_RING_PT, STRIP_RING_PT, look.palette.call_speaking);
    }
    // One badge: microphone off, else sound off (sound off has the microphone off too).
    let badge = match person.audio {
        PersonAudio::Heard => None,
        PersonAudio::MicOff | PersonAudio::SoundOff => Some(&MIC_OFF),
    };
    if let Some(mark) = badge {
        let offset_pt = AVATAR_STRIP.side_pt - AVATAR_STRIP.ring_pt + AVATAR_STRIP.overhang_pt;
        avatar = avatar.child(
            el().absolute(offset_pt, offset_pt)
                .size(AVATAR_STRIP.ring_pt, AVATAR_STRIP.ring_pt)
                .radius(AVATAR_STRIP.ring_pt / 2.0)
                .fill(ink.badge)
                .outline(STRIP_RING_PT, 0.0, ink.badge)
                .center()
                .a11y_hidden()
                .child(icon(mark, AVATAR_STRIP.mark_pt).color(ink.badge_ink)),
        );
    }
    col()
        .key(format!("call-strip-{}", person.user))
        .w(STRIP_COLUMN_PT)
        .items_center()
        .gap(STRIP_NAME_GAP_PT)
        .role("listitem")
        .label(strings::call_person(name, person.talking, person.audio))
        .child(avatar)
        .child(
            text(name)
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_secondary)
                .max_lines(1)
                .a11y_hidden(),
        )
}

/// The last place on a strip with no room for everyone: "+n".
fn more(rest: usize, ink: &StageInk, look: &Look) -> El {
    col()
        .w(STRIP_COLUMN_PT)
        .items_center()
        .role("listitem")
        .label(strings::call_more(rest))
        .child(
            el().size(AVATAR_STRIP.side_pt, AVATAR_STRIP.side_pt)
                .radius(look.radius(AVATAR_STRIP.radius))
                .fill(ink.tile)
                .center()
                .child(
                    text(format!("+{rest}"))
                        .font(look.font(TYPE_BODY_STRONG))
                        .color(look.palette.text_primary)
                        .a11y_hidden(),
                ),
        )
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
