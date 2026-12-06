//! The avatar row (`docs/design.md` §17.12): everyone without a tile, one line along the
//! bottom of the tiles, centred, 6 pt apart; each avatar wearing the strip's marks (the talking
//! ring outside it, mic off at the bottom right) and a camera badge at the top right for a
//! camera waiting for a tile; the last place "+n", which opens the people list beside it. The
//! names show in the spoken names (and the people list).
//!
//! Owns the row's look; who is in it, and how many fold into "+n", is `call_places`'.

use rune::{El, el, icon, row, text};

use super::{Shown, StagePlace};
use crate::call::shown::Person;
use crate::call_places::Placement;
use crate::call_scene::RowPlan;
use crate::design::{
    AVATAR_ROW_GAP_PT, FOCUS_RING_PT, Look, STRIP_RING_PT, StageInk, TYPE_SMALL_MEDIUM, row_avatar,
};
use crate::icons::{CAMERA, MIC_OFF};
use crate::person_avatar::person_avatar;
use crate::shell::Shell;
use crate::strings;

/// The key of the stage's row's "+n".
pub(crate) const ROW_MORE_KEY: &str = "call-row-more";
/// The key of the call viewer's row's "+n".
pub(crate) const VIEWER_ROW_MORE_KEY: &str = "call-viewer-row-more";

/// The row of `placement` across `width_pt`, at the bottom of a room `height_pt` tall.
pub(super) fn avatar_row(
    shown: &Shown<'_>,
    people: &[Person],
    placement: &Placement,
    plan: RowPlan,
    [width_pt, height_pt]: [f32; 2],
    look: &Look,
) -> El {
    let ink = StageInk::of(look);
    let in_viewer = shown.place == StagePlace::Viewer;
    let avatars = placement.row.iter().filter_map(|user| {
        let person = people.iter().find(|person| person.user == *user)?;
        Some(row_person(shown, person, plan.avatar_pt, &ink, look))
    });
    let more = (placement.more > 0).then(|| {
        let key = if in_viewer {
            VIEWER_ROW_MORE_KEY
        } else {
            ROW_MORE_KEY
        };
        more_place(key, placement.more, plan.avatar_pt, &ink, look)
    });
    row()
        .key(if in_viewer {
            "call-viewer-row"
        } else {
            "call-row"
        })
        .pin(Some(0.0), Some(height_pt - plan.band_pt), None, None)
        .size(width_pt, plan.band_pt)
        .gap(AVATAR_ROW_GAP_PT)
        .center()
        .role("group")
        .label(strings::call_others(placement.row.len() + placement.more))
        .children(avatars)
        .children(more)
}

/// One person in the row: their avatar, ringed while they talk, mic off at its bottom right, a
/// camera waiting for a tile at its top right.
fn row_person(shown: &Shown<'_>, person: &Person, side_pt: f32, ink: &StageInk, look: &Look) -> El {
    let size = row_avatar(side_pt);
    let own_name = person.name.as_deref().unwrap_or(strings::someone());
    let name = if person.you {
        strings::call_you()
    } else {
        own_name
    };
    let mut label = strings::call_person(name, person.talking, person.audio);
    if person.camera {
        label = strings::call_person_camera(&label);
    }
    let mut avatar = el()
        .key(format!(
            "{}-{}",
            if shown.place == StagePlace::Viewer {
                "call-viewer-row"
            } else {
                "call-row"
            },
            person.user
        ))
        .size(side_pt, side_pt)
        .radius(look.radius(size.radius))
        .role("listitem")
        .label(label)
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
    let badge = |mark, colour, top: bool| {
        let offset_pt = side_pt - size.ring_pt + size.overhang_pt;
        el().absolute(offset_pt, if top { -size.overhang_pt } else { offset_pt })
            .size(size.ring_pt, size.ring_pt)
            .radius(size.ring_pt / 2.0)
            .fill(ink.badge)
            .outline(STRIP_RING_PT, 0.0, ink.badge)
            .center()
            .a11y_hidden()
            .child(icon(mark, size.mark_pt).color(colour))
    };
    if person.audio.mic_off() {
        avatar = avatar.child(badge(&MIC_OFF, ink.badge_ink, false));
    }
    if person.camera {
        avatar = avatar.child(badge(&CAMERA, look.palette.accent, true));
    }
    avatar
}

/// The row's last place: "+n", which opens the people list beside it.
fn more_place(key: &'static str, rest: usize, side_pt: f32, ink: &StageInk, look: &Look) -> El {
    let size = row_avatar(side_pt);
    el().key(key)
        .size(side_pt, side_pt)
        .radius(look.radius(size.radius))
        .fill(ink.tile)
        .hover(ink.control_hover)
        .role("button")
        .label(strings::call_more_people(rest))
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(move |shell: &mut Shell, tx| shell.call_more_pressed(key.to_owned(), tx))
        .center()
        .child(
            text(format!("+{rest}"))
                .font(look.font(TYPE_SMALL_MEDIUM))
                .color(look.palette.text_primary)
                .max_lines(1)
                .a11y_hidden(),
        )
}
