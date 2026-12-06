//! A voice call's stage grown into its room of avatars (`docs/design.md` §17.12; Christian,
//! 2026-12-06: the strip inline, or a grid when grown, nothing fancier than that): as tall as
//! the video stage would be, 64 pt avatars in 104 pt cells with their names under them, ringed
//! while they talk, the last cell "+n" (which opens the people list) past what fits; then the
//! call's controls in their own row, ⌃ first, which puts the strip back.
//!
//! Owns the room's look; who shows is `call_places`', its height the shell's.

use rune::{El, col, el, icon, row, text};

use super::controls::{call_controls, status};
use super::stage_controls::ControlsExtra;
use super::video::tile_room;
use super::{CONTROLS_KEY, STAGE_KEY, Shown, StagePart};
use crate::call::pill::Problem;
use crate::call::shown::{Person, YourCamera, YourMic};
use crate::call_scene::voice_room_fits;
use crate::design::{
    CONTROL_GAP_PT, FOCUS_RING_PT, Look, RADIUS_PILL, STRIP_RING_PT, StageInk, Surfaces,
    TILE_GAP_PT, TYPE_BODY_STRONG, TYPE_CAPTION, VIDEO_CONTROLS_ROW_PT, VIDEO_STAGE_PAD_PT,
    VOICE_ROOM_AVATAR_PT, VOICE_ROOM_CELL_PT, VOICE_ROOM_INSET_PT, VOICE_ROOM_NAME_GAP_PT,
    row_avatar,
};
use crate::icons::MIC_OFF;
use crate::person_avatar::person_avatar;
use crate::shell::Shell;
use crate::strings;

/// The key of the room's "+n".
pub(crate) const VOICE_MORE_KEY: &str = "call-voice-more";

/// The grown voice stage: the room of avatars, then the controls in their own row.
pub(super) fn stage(
    shown: &Shown<'_>,
    people: &[Person],
    problem: Option<Problem>,
    mic: YourMic,
    camera: YourCamera,
    ink: &StageInk,
    look: &Look,
) -> El {
    let height = shown.video_height_pt;
    let room = tile_room(shown.widths.stage, height, false);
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
                ..ControlsExtra::default()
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
                        .child(cells(shown, people, room, ink, look)),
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

/// The cells, centred in `room`, as many columns as fit (fewer when fewer people) and rows as
/// they need.
fn cells(
    shown: &Shown<'_>,
    people: &[Person],
    room: crate::call_layout::Room,
    ink: &StageInk,
    look: &Look,
) -> El {
    let frame = el()
        .key("call-voice-room")
        .size(room.width_pt, room.height_pt)
        .role("list");
    let Some(placed) = shown.voice else {
        return frame;
    };
    let who: Vec<&Person> = placed
        .people
        .iter()
        .filter_map(|user| people.iter().find(|person| person.user == *user))
        .collect();
    let count = who.len() + usize::from(placed.more > 0);
    let [fit_columns, _] = voice_room_fits(room);
    let columns = fit_columns.min(count).max(1);
    let rows = count.div_ceil(columns);
    #[expect(clippy::cast_precision_loss, reason = "a few dozen cells")]
    let span = |cells: usize| cells as f32 * (VOICE_ROOM_CELL_PT + TILE_GAP_PT) - TILE_GAP_PT;
    let top = ((room.height_pt - span(rows)) / 2.0).floor().max(0.0);
    let at = |index: usize| {
        let row_index = index / columns;
        let in_row = columns.min(count - row_index * columns);
        let left = ((room.width_pt - span(in_row)) / 2.0).floor().max(0.0);
        #[expect(clippy::cast_precision_loss, reason = "a few dozen cells")]
        let x = left + (index % columns) as f32 * (VOICE_ROOM_CELL_PT + TILE_GAP_PT);
        #[expect(clippy::cast_precision_loss, reason = "a few dozen cells")]
        let y = top + row_index as f32 * (VOICE_ROOM_CELL_PT + TILE_GAP_PT);
        (x, y)
    };
    let mut children: Vec<El> = who
        .iter()
        .enumerate()
        .map(|(index, person)| {
            let (x, y) = at(index);
            cell(shown, person, ink, look).pin(Some(x), Some(y), None, None)
        })
        .collect();
    if placed.more > 0 {
        let (x, y) = at(who.len());
        children.push(more_cell(placed.more, ink, look).pin(Some(x), Some(y), None, None));
    }
    frame.children(children)
}

/// One person: their 64 pt avatar, ringed while they talk, mic off at its bottom right, and
/// their name under it.
fn cell(shown: &Shown<'_>, person: &Person, ink: &StageInk, look: &Look) -> El {
    let size = row_avatar(VOICE_ROOM_AVATAR_PT);
    let own_name = person.name.as_deref().unwrap_or(strings::someone());
    let name = if person.you {
        strings::call_you()
    } else {
        own_name
    };
    let mut avatar = el()
        .size(VOICE_ROOM_AVATAR_PT, VOICE_ROOM_AVATAR_PT)
        .radius(look.radius(size.radius))
        .child(person_avatar(
            own_name,
            shown.photos.user(shown.account, person.user),
            size,
            None,
            ink.badge,
            look,
        ));
    if person.talking {
        avatar = avatar.outline(STRIP_RING_PT, STRIP_RING_PT, look.palette.call_speaking);
    }
    if person.audio.mic_off() {
        let offset_pt = VOICE_ROOM_AVATAR_PT - size.ring_pt + size.overhang_pt;
        avatar = avatar.child(
            el().absolute(offset_pt, offset_pt)
                .size(size.ring_pt, size.ring_pt)
                .radius(size.ring_pt / 2.0)
                .fill(ink.badge)
                .outline(STRIP_RING_PT, 0.0, ink.badge)
                .center()
                .a11y_hidden()
                .child(icon(&MIC_OFF, size.mark_pt).color(ink.badge_ink)),
        );
    }
    col()
        .key(format!("call-voice-{}", person.user))
        .w(VOICE_ROOM_CELL_PT)
        .pt(VOICE_ROOM_INSET_PT)
        .gap(VOICE_ROOM_NAME_GAP_PT)
        .items_center()
        .role("listitem")
        .label(strings::call_person(name, person.talking, person.audio))
        .child(avatar)
        .child(
            text(name.to_owned())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_secondary)
                .max_lines(1)
                .a11y_hidden(),
        )
}

/// The last cell past what fits: "+n" (the people list beside it), "Everyone" under it.
fn more_cell(rest: usize, ink: &StageInk, look: &Look) -> El {
    let size = row_avatar(VOICE_ROOM_AVATAR_PT);
    col()
        .w(VOICE_ROOM_CELL_PT)
        .pt(VOICE_ROOM_INSET_PT)
        .gap(VOICE_ROOM_NAME_GAP_PT)
        .items_center()
        .child(
            el().key(VOICE_MORE_KEY)
                .size(VOICE_ROOM_AVATAR_PT, VOICE_ROOM_AVATAR_PT)
                .radius(look.radius(size.radius))
                .fill(ink.tile)
                .hover(ink.control_hover)
                .role("button")
                .label(strings::call_more_people(rest))
                .focusable(true)
                .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
                .on_press_tx(|shell: &mut Shell, tx| {
                    shell.call_more_pressed(VOICE_MORE_KEY.to_owned(), tx);
                })
                .center()
                .child(
                    text(format!("+{rest}"))
                        .font(look.font(TYPE_BODY_STRONG))
                        .color(look.palette.text_primary)
                        .a11y_hidden(),
                ),
        )
        .child(
            text(strings::call_everyone())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_secondary)
                .max_lines(1)
                .a11y_hidden(),
        )
}
