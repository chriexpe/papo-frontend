//! One person in a call as a 28 pt row (`docs/design.md` §17.1): a 20 pt avatar ringed in
//! `call.speaking` while they talk, their name (brighter while they talk), and their marks at
//! the end (microphone off and sound off in `danger`). The rows under a call channel in the list
//! and the people list (§17.12) are both these.
//!
//! Owns the row's look, its spoken name and its focus; where it sits and what a press does are
//! the caller's.

use rune::{Color, El, el, icon, row, text};

use crate::avatar_photos::AvatarPhoto;
use crate::call::shown::Person;
use crate::design::{
    AVATAR_PARTICIPANT, FOCUS_RING_PT, Look, PARTICIPANT_MARK_PT, PARTICIPANT_RING_PT,
    PARTICIPANT_ROW_HEIGHT_PT, RADIUS_CONTROL, SPACE_MD, SPACE_SM, TYPE_SMALL,
};
use crate::icons::{HEADPHONES_OFF, MIC_OFF};
use crate::person_avatar::person_avatar;
use crate::strings;

/// `person`'s row, keyed `key`, named `name` (their own, or "You"), their avatar drawn from
/// `photo` on `backdrop` (the surface under the row, which the talking ring is cut from).
pub(crate) fn participant_row(
    key: String,
    person: &Person,
    name: &str,
    photo: Option<&AvatarPhoto>,
    backdrop: Color,
    look: &Look,
) -> El {
    // The avatar is theirs, whatever the row calls them.
    let own_name = person.name.as_deref().unwrap_or(name);
    let mut avatar = el()
        .size(AVATAR_PARTICIPANT.side_pt, AVATAR_PARTICIPANT.side_pt)
        .radius(look.radius(AVATAR_PARTICIPANT.radius))
        .child(person_avatar(
            own_name,
            photo,
            AVATAR_PARTICIPANT,
            None,
            backdrop,
            look,
        ));
    if person.talking {
        avatar = avatar.outline(
            PARTICIPANT_RING_PT,
            PARTICIPANT_RING_PT,
            look.palette.call_speaking,
        );
    }
    // Talking brightens the name; its weight stays.
    let colour = if person.talking {
        look.palette.text_primary
    } else {
        look.palette.text_secondary
    };
    let marks = [
        (person.audio.mic_off(), &MIC_OFF),
        (person.audio.sound_off(), &HEADPHONES_OFF),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, mark)| {
        icon(mark, PARTICIPANT_MARK_PT)
            .color(look.palette.danger)
            .a11y_hidden()
    });
    row()
        .key(key)
        .w_full()
        .h(PARTICIPANT_ROW_HEIGHT_PT)
        .gap(look.space(SPACE_MD))
        .center_y()
        .radius(look.radius(RADIUS_CONTROL))
        .hover(look.palette.surface_hover)
        .role("button")
        .label(strings::call_person(name, person.talking, person.audio))
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .child(avatar)
        .child(
            text(name.to_owned())
                .font(look.font(TYPE_SMALL))
                .color(colour)
                .max_lines(1)
                .grow(1.0)
                .min_w(0.0)
                .a11y_hidden(),
        )
        .child(row().gap(look.space(SPACE_SM)).center_y().children(marks))
}
