//! Which picture the call's stage spotlights (`docs/design.md` §17.2): a press on a tile
//! spotlights it, and a press on the spotlit one (or its Show everyone) puts everyone back. The
//! newest screen share takes the spotlight by itself, unless someone is spotlit by hand; your own
//! share never does. Show everyone puts every share's spotlight back until a newer share starts.
//! There is no active-speaker switching: nothing moves because someone talks.
//!
//! Owns the selection, kept per call, and which tiles the stage has; the stage's look is the
//! views'.

use papo_sdk::{AccountId, CallAttemptId, Uuid, VideoKind};

use crate::call::shown::Person;

/// One tile on the stage: a person's camera or their screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct TileKey {
    pub(crate) user: Uuid,
    pub(crate) kind: VideoKind,
}

impl TileKey {
    /// `user`'s screen.
    pub(crate) fn screen(user: Uuid) -> TileKey {
        TileKey {
            user,
            kind: VideoKind::Screen,
        }
    }

    /// `user`'s camera (or their avatar, with it off).
    pub(crate) fn camera(user: Uuid) -> TileKey {
        TileKey {
            user,
            kind: VideoKind::Camera,
        }
    }
}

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

/// The stage's selection for the client's call.
#[derive(Debug, Default)]
pub(crate) struct Spotlight {
    call: Option<(AccountId, CallAttemptId)>,
    /// The tile spotlit by a press, while it is on the stage (gone, it is forgotten, so coming
    /// back doesn't spotlight it again).
    by_hand: Option<TileKey>,
    /// Others' screen shares, oldest first.
    shares: Vec<TileKey>,
    /// The shares Show everyone put back, while they last: none takes the spotlight again.
    put_back: Vec<TileKey>,
}

impl Spotlight {
    /// The client's call is `call`, with `people` on its stage now; a new call starts with
    /// everyone in the grid.
    pub(crate) fn observe(&mut self, call: Option<(AccountId, CallAttemptId)>, people: &[Person]) {
        if self.call != call {
            *self = Spotlight {
                call,
                ..Spotlight::default()
            };
        }
        let on_stage = on_stage(people);
        if self.by_hand.is_some_and(|hand| !on_stage.contains(&hand)) {
            self.by_hand = None;
        }
        let sharing: Vec<TileKey> = people
            .iter()
            .filter(|person| !person.you && person.sharing)
            .map(|person| TileKey::screen(person.user))
            .collect();
        self.shares.retain(|share| sharing.contains(share));
        for share in sharing {
            if !self.shares.contains(&share) {
                self.shares.push(share);
            }
        }
        let shares = &self.shares;
        self.put_back.retain(|share| shares.contains(share));
    }

    /// The spotlit tile among `on_stage`, if one is.
    pub(crate) fn spotlit(&self, on_stage: &[TileKey]) -> Option<TileKey> {
        if let Some(hand) = self.by_hand.filter(|hand| on_stage.contains(hand)) {
            return Some(hand);
        }
        self.newest_share()
            .filter(|share| on_stage.contains(share))
            .filter(|share| !self.put_back.contains(share))
    }

    /// A press on `tile` (or Enter or Space on it): the spotlit one puts everyone back, another
    /// is spotlit.
    pub(crate) fn pressed(&mut self, tile: TileKey, on_stage: &[TileKey]) {
        if self.spotlit(on_stage) == Some(tile) {
            self.everyone();
        } else {
            self.by_hand = Some(tile);
        }
    }

    /// Show everyone: the grid back, and every share's spotlight put back.
    pub(crate) fn everyone(&mut self) {
        self.by_hand = None;
        self.put_back.clone_from(&self.shares);
    }

    fn newest_share(&self) -> Option<TileKey> {
        self.shares.last().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::fixtures::{me, user};

    fn call(attempt: u64) -> (AccountId, CallAttemptId) {
        (me(), CallAttemptId::from_raw(attempt))
    }

    /// `present` on the stage, `sharing` of them sharing their screens.
    fn people(present: &[u128], sharing: &[u128]) -> Vec<Person> {
        present
            .iter()
            .map(|&n| Person {
                user: user(n),
                name: None,
                you: false,
                talking: false,
                audio: crate::call::shown::PersonAudio::Heard,
                camera: false,
                sharing: sharing.contains(&n),
            })
            .collect()
    }

    #[test]
    fn a_press_spotlights_a_tile_and_a_press_on_it_puts_everyone_back() {
        let mut spot = Spotlight::default();
        let people = people(&[2, 3], &[]);
        spot.observe(Some(call(1)), &people);
        let on_stage = on_stage(&people);
        assert_eq!(spot.spotlit(&on_stage), None);
        spot.pressed(TileKey::camera(user(2)), &on_stage);
        assert_eq!(spot.spotlit(&on_stage), Some(TileKey::camera(user(2))));
        spot.pressed(TileKey::camera(user(2)), &on_stage);
        assert_eq!(spot.spotlit(&on_stage), None);
    }

    #[test]
    fn the_newest_share_takes_the_spotlight_unless_someone_is_spotlit_by_hand() {
        let mut spot = Spotlight::default();
        let one = people(&[2, 3], &[2]);
        spot.observe(Some(call(1)), &one);
        assert_eq!(
            spot.spotlit(&on_stage(&one)),
            Some(TileKey::screen(user(2)))
        );

        let two = people(&[2, 3], &[2, 3]);
        spot.observe(Some(call(1)), &two);
        let on_stage = on_stage(&two);
        assert_eq!(
            spot.spotlit(&on_stage),
            Some(TileKey::screen(user(3))),
            "newest"
        );

        spot.pressed(TileKey::camera(user(2)), &on_stage);
        assert_eq!(spot.spotlit(&on_stage), Some(TileKey::camera(user(2))));
    }

    #[test]
    fn your_own_share_never_takes_the_spotlight() {
        let mut spot = Spotlight::default();
        let mut people = people(&[2], &[2]);
        people[0].you = true;
        spot.observe(Some(call(1)), &people);
        assert_eq!(spot.spotlit(&on_stage(&people)), None);
    }

    #[test]
    fn show_everyone_puts_every_share_back_until_a_newer_one_starts() {
        let mut spot = Spotlight::default();
        let two = people(&[2, 3], &[2, 3]);
        spot.observe(Some(call(1)), &two);
        spot.everyone();
        assert_eq!(spot.spotlit(&on_stage(&two)), None);
        // The newest share stops: the older one was put back too.
        let one = people(&[2, 3], &[2]);
        spot.observe(Some(call(1)), &one);
        assert_eq!(spot.spotlit(&on_stage(&one)), None);
        // A newer one starts.
        let newer = people(&[2, 3, 4], &[2, 4]);
        spot.observe(Some(call(1)), &newer);
        assert_eq!(
            spot.spotlit(&on_stage(&newer)),
            Some(TileKey::screen(user(4)))
        );
    }

    #[test]
    fn a_spotlit_tile_that_leaves_is_forgotten_and_a_new_call_gives_the_grid_back() {
        let mut spot = Spotlight::default();
        let both = people(&[2, 3], &[]);
        spot.observe(Some(call(1)), &both);
        spot.pressed(TileKey::camera(user(2)), &on_stage(&both));
        spot.observe(Some(call(1)), &people(&[3], &[]));
        spot.observe(Some(call(1)), &both);
        assert_eq!(
            spot.spotlit(&on_stage(&both)),
            None,
            "they left and came back"
        );

        spot.pressed(TileKey::camera(user(2)), &on_stage(&both));
        spot.observe(Some(call(2)), &both);
        assert_eq!(spot.spotlit(&on_stage(&both)), None, "a new call");
    }
}
