//! The stage's strip (`docs/design.md` §17.2): the avatars of the people in the room, ringed
//! while they talk, with their one badge and their name; as many as fit beside what is said and
//! the controls, then "+n", which opens the people list (`call_people`).
//!
//! Owns the strip's row and its people; the stage around it is `call_stage`'s.

use rune::{El, col, el, icon, row, text};

use super::{CONTROLS_KEY, Shown, StagePart, StageWidths};
use crate::call::shown::{Person, PersonAudio};
use crate::design::{
    AVATAR_STRIP, FOCUS_RING_PT, Look, STAGE_PAD_PT, STRIP_COLUMN_PT, STRIP_GAP_PT,
    STRIP_NAME_GAP_PT, STRIP_RING_PT, STRIP_RING_REACH_PT, StageInk, TYPE_BODY_STRONG,
    TYPE_CAPTION,
};
use crate::icons::MIC_OFF;
use crate::person_avatar::person_avatar;
use crate::shell::Shell;
use crate::strings;

/// The strip: the avatars, then `room` (what is said beside them), then `controls` at the end.
pub(super) fn strip_row(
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
    // Who shows is the slot rule's (`call_places`); before the first placement, the first who
    // fit.
    let (who, rest): (Vec<&Person>, usize) = if let Some(placed) = shown.strip {
        let who = placed
            .people
            .iter()
            .filter_map(|user| people.iter().find(|person| person.user == *user))
            .collect();
        (who, placed.more)
    } else {
        let rest = folded(people.len(), fit).unwrap_or(0);
        (people[..people.len() - rest].iter().collect(), rest)
    };
    for person in who {
        strip = strip.child(strip_person(shown, person, ink, look));
    }
    if rest > 0 {
        strip = strip.child(more(rest, ink, look));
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
pub(super) fn measured(part: El, which: StagePart) -> El {
    part.on_layout(move |shell: &mut Shell, rect: [f32; 4]| shell.stage_measured(which, rect[2]))
}

/// How many avatar columns fit beside the `line` and the `controls` the strip shows, as last
/// measured (all of them before the stage's first layout).
pub(super) fn fitting(widths: StageWidths, people: usize, line: bool, controls: bool) -> usize {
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

/// How many of `people` fold into "+n" when `fit` columns fit: none while all fit, else all
/// but the columns before "+n".
pub(super) fn folded(people: usize, fit: usize) -> Option<usize> {
    (people > fit).then(|| people - fit.saturating_sub(1))
}

/// One person on the strip: their avatar, ringed while they talk, their one badge (microphone
/// off, else sound off), and their name under it ("You" for you).
pub(super) fn strip_person(shown: &Shown<'_>, person: &Person, ink: &StageInk, look: &Look) -> El {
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

/// The element key of the strip's "+n".
pub(crate) const STRIP_MORE_KEY: &str = "call-strip-more";

/// The last place on a strip with no room for everyone: "+n", which opens the people list
/// beside it (§17.12).
pub(super) fn more(rest: usize, ink: &StageInk, look: &Look) -> El {
    col().w(STRIP_COLUMN_PT).items_center().child(
        el().key(STRIP_MORE_KEY)
            .size(AVATAR_STRIP.side_pt, AVATAR_STRIP.side_pt)
            .radius(look.radius(AVATAR_STRIP.radius))
            .fill(ink.tile)
            .hover(look.on_pill(look.palette.surface_pill_hover))
            .role("button")
            .label(strings::call_more_people(rest))
            .focusable(true)
            .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
            .on_press_tx(|shell: &mut Shell, tx| {
                shell.call_more_pressed(STRIP_MORE_KEY.to_owned(), tx);
            })
            .center()
            .child(
                text(format!("+{rest}"))
                    .font(look.font(TYPE_BODY_STRONG))
                    .color(look.palette.text_primary)
                    .a11y_hidden(),
            ),
    )
}
