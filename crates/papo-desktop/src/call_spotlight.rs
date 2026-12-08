//! Desktop stage ordering for SDK UI spotlight tiles.

use crate::call::shown::Person;
pub(crate) use papo_sdk_ui::{Spotlight, TileKey};

/// The tiles on the stage, in their order: everyone's camera tile, then each screen shared.
pub(crate) fn on_stage(people: &[Person]) -> Vec<TileKey> {
    people
        .iter()
        .map(|person| TileKey::camera(person.user))
        .chain(
            people
                .iter()
                .filter(|person| person.sharing)
                .map(|person| TileKey::screen(person.user)),
        )
        .collect()
}
