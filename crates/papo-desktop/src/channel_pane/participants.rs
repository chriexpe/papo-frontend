//! Who is in a call channel, under its row in the list (`docs/design.md` §17.1): 28 pt rows on
//! the name column (`participant_row`). Up to five, then
//! "{n} more", which opens the channel. A row opens the person's card beside it; nothing here
//! joins.
//!
//! Owns these rows' look and presses; who is there, who talks and their marks come from the
//! call state (`call::shown`).

use papo_sdk::{AccountId, Uuid};
use rune::{El, row, text};

use crate::avatar_photos::AvatarPhotos;
use crate::call::shown::Person;
use crate::design::{
    FOCUS_RING_PT, Look, PARTICIPANT_INDENT_PT, PARTICIPANT_ROW_HEIGHT_PT, PARTICIPANT_ROWS_MAX,
    RADIUS_CONTROL, SPACE_MD, TYPE_SMALL,
};
use crate::participant_row::participant_row;
use crate::shell::Shell;
use crate::strings;

/// The element key of person `user`'s row under call channel `channel`.
pub(crate) fn participant_key(channel: &str, user: Uuid) -> String {
    format!("call-person-{channel}-{user}")
}

/// The rows under call channel `channel` (its id as the list keys it) for `people`, as
/// `account` sees them.
pub(super) fn rows(
    account: AccountId,
    channel: &str,
    people: &[Person],
    photos: &AvatarPhotos,
    look: &Look,
) -> Vec<El> {
    let shown = people.len().min(PARTICIPANT_ROWS_MAX);
    let mut rows: Vec<El> = people[..shown]
        .iter()
        .map(|person| person_row(account, channel, person, photos, look))
        .collect();
    let rest = people.len() - shown;
    if rest > 0 {
        rows.push(more_row(channel, rest, look));
    }
    rows
}

fn person_row(
    account: AccountId,
    channel: &str,
    person: &Person,
    photos: &AvatarPhotos,
    look: &Look,
) -> El {
    let name = person.name.as_deref().unwrap_or(strings::someone());
    let key = participant_key(channel, person.user);
    let pressed = (account, channel.to_owned(), person.user, key.clone());
    participant_row(
        key,
        person,
        name,
        photos.user(account, person.user),
        look.palette.surface_sidebar,
        look,
    )
    .pl(PARTICIPANT_INDENT_PT)
    .pr(look.space(SPACE_MD))
    .on_press_tx(move |shell: &mut Shell, tx| {
        let (account, channel, user, key) = pressed.clone();
        shell.call_person_pressed(account, &channel, user, key, tx);
    })
}

/// "{n} more": opens the channel, where the stage shows everyone.
fn more_row(channel: &str, rest: usize, look: &Look) -> El {
    let id = channel.to_owned();
    row()
        .key(format!("call-more-{channel}"))
        .w_full()
        .h(PARTICIPANT_ROW_HEIGHT_PT)
        .pl(PARTICIPANT_INDENT_PT)
        .pr(look.space(SPACE_MD))
        .center_y()
        .radius(look.radius(RADIUS_CONTROL))
        .hover(look.palette.surface_hover)
        .role("button")
        .label(strings::call_more(rest))
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(move |shell: &mut Shell, tx| shell.select_channel(&id, tx))
        .child(
            text(strings::call_more(rest))
                .font(look.font(TYPE_SMALL))
                .color(look.palette.text_muted)
                .a11y_hidden(),
        )
}
