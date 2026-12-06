//! The people list (`docs/design.md` §17.12): everyone in a call, opened by the "+n" that ends
//! the stage's strip, as a menu grown beside it. Its rows are the ones under a call channel
//! (`participant_row`, 28 pt), in the list's order (`call::shown::listed`: those talking first,
//! then A–Z; held while the pointer is on it, so a row never moves under it), scrolling past
//! ten. A row turns the list into that person's menu (§17.6), in the
//! call you're in, or their profile card outside it (as a row under a call channel opens it);
//! yours opens nothing.
//!
//! Owns the list's look; who is there is `call::shown`'s, its presses the shell's
//! (`shell/call_person.rs`).

use papo_sdk::{AccountId, Uuid};
use rune::{El, ScrollSpec, col};

use crate::avatar_photos::AvatarPhotos;
use crate::call::shown::Person;
use crate::design::{Look, PARTICIPANT_ROW_HEIGHT_PT, PEOPLE_LIST_ROWS_MAX, SPACE_SM};
use crate::participant_row::participant_row;
use crate::shell::Shell;
use crate::strings;

/// Whose people the open list shows: the call on `channel`, as `account` sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CallPeople {
    pub(crate) account: AccountId,
    pub(crate) channel: Uuid,
}

/// The element key of `user`'s row in the list.
pub(crate) fn people_row_key(user: Uuid) -> String {
    format!("call-people-{user}")
}

/// The list's body: `people`, already in the list's order.
pub(crate) fn body(list: CallPeople, people: &[Person], photos: &AvatarPhotos, look: &Look) -> El {
    #[expect(clippy::cast_precision_loss, reason = "ten rows")]
    let most_pt = PEOPLE_LIST_ROWS_MAX as f32 * PARTICIPANT_ROW_HEIGHT_PT;
    col()
        .w_full()
        .max_h(most_pt)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_hover_change(|shell: &mut Shell, on, _| shell.call_list_hovered(on))
        .child(
            col()
                .w_full()
                .role("list")
                .label(strings::call_people())
                .children(people.iter().map(|person| row(list, person, photos, look))),
        )
}

/// One person's row: a press opens what they offer here; yours is only read.
fn row(list: CallPeople, person: &Person, photos: &AvatarPhotos, look: &Look) -> El {
    let name = if person.you {
        strings::call_you()
    } else {
        person.name.as_deref().unwrap_or(strings::someone())
    };
    let key = people_row_key(person.user);
    let row = participant_row(
        key,
        person,
        name,
        photos.user(list.account, person.user),
        look.palette.surface_pill,
        look,
    )
    .px(look.space(SPACE_SM));
    if person.you {
        return row
            .role("listitem")
            .focusable(false)
            .hover(rune::Color::TRANSPARENT);
    }
    let user = person.user;
    row.on_press_tx(move |shell: &mut Shell, tx| shell.call_people_row_pressed(list, user, tx))
}
