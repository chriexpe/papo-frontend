//! Which picture the call's stage spotlights (`docs/design.md` §17.2): a press on a tile
//! spotlights it, and a press on the spotlit one (or its Show everyone) puts everyone back. The
//! newest screen share takes the spotlight by itself, unless someone is spotlit by hand; your own
//! share never does. Show everyone puts a share's spotlight back until a newer share starts. There
//! is no active-speaker switching: nothing moves because someone talks.
//!
//! Owns the selection, kept per call; what the tiles are, and the stage's look, are the views'.

use papo_sdk::{AccountId, CallAttemptId, Uuid, VideoKind};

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

/// The stage's selection for the client's call.
#[derive(Debug, Default)]
pub(crate) struct Spotlight {
    call: Option<(AccountId, CallAttemptId)>,
    /// The tile spotlit by a press, while it is on the stage.
    by_hand: Option<TileKey>,
    /// Others' screen shares, oldest first.
    shares: Vec<TileKey>,
    /// The share Show everyone put back: it doesn't take the spotlight again.
    put_back: Option<TileKey>,
}

impl Spotlight {
    /// The client's call is `call` and others share `sharing` now; a new call starts with
    /// everyone in the grid.
    pub(crate) fn observe(
        &mut self,
        call: Option<(AccountId, CallAttemptId)>,
        sharing: impl IntoIterator<Item = Uuid>,
    ) {
        if self.call != call {
            *self = Spotlight {
                call,
                ..Spotlight::default()
            };
        }
        let now: Vec<TileKey> = sharing.into_iter().map(TileKey::screen).collect();
        self.shares.retain(|share| now.contains(share));
        for share in now {
            if !self.shares.contains(&share) {
                self.shares.push(share);
            }
        }
        if self
            .put_back
            .is_some_and(|share| !self.shares.contains(&share))
        {
            self.put_back = None;
        }
    }

    /// The spotlit tile among `on_stage`, if one is.
    pub(crate) fn spotlit(&self, on_stage: &[TileKey]) -> Option<TileKey> {
        if let Some(hand) = self.by_hand.filter(|hand| on_stage.contains(hand)) {
            return Some(hand);
        }
        self.newest_share()
            .filter(|share| on_stage.contains(share))
            .filter(|share| self.put_back != Some(*share))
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

    /// Show everyone: the grid back, and the newest share's spotlight put back.
    pub(crate) fn everyone(&mut self) {
        self.by_hand = None;
        self.put_back = self.newest_share();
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

    fn stage(cameras: &[u128], screens: &[u128]) -> Vec<TileKey> {
        cameras
            .iter()
            .map(|&n| TileKey::camera(user(n)))
            .chain(screens.iter().map(|&n| TileKey::screen(user(n))))
            .collect()
    }

    #[test]
    fn a_press_spotlights_a_tile_and_a_press_on_it_puts_everyone_back() {
        let mut spot = Spotlight::default();
        spot.observe(Some(call(1)), []);
        let on_stage = stage(&[2, 3], &[]);
        assert_eq!(spot.spotlit(&on_stage), None);
        spot.pressed(TileKey::camera(user(2)), &on_stage);
        assert_eq!(spot.spotlit(&on_stage), Some(TileKey::camera(user(2))));
        spot.pressed(TileKey::camera(user(2)), &on_stage);
        assert_eq!(spot.spotlit(&on_stage), None);
    }

    #[test]
    fn the_newest_share_takes_the_spotlight_unless_someone_is_spotlit_by_hand() {
        let mut spot = Spotlight::default();
        spot.observe(Some(call(1)), [user(2)]);
        let on_stage = stage(&[2, 3], &[2]);
        assert_eq!(spot.spotlit(&on_stage), Some(TileKey::screen(user(2))));

        spot.observe(Some(call(1)), [user(2), user(3)]);
        let on_stage = stage(&[2, 3], &[2, 3]);
        assert_eq!(
            spot.spotlit(&on_stage),
            Some(TileKey::screen(user(3))),
            "newest"
        );

        spot.pressed(TileKey::camera(user(2)), &on_stage);
        assert_eq!(spot.spotlit(&on_stage), Some(TileKey::camera(user(2))));
    }

    #[test]
    fn show_everyone_puts_a_share_back_until_a_newer_one_starts() {
        let mut spot = Spotlight::default();
        spot.observe(Some(call(1)), [user(2)]);
        spot.everyone();
        let on_stage = stage(&[2, 3], &[2]);
        assert_eq!(spot.spotlit(&on_stage), None);
        spot.observe(Some(call(1)), [user(2), user(3)]);
        assert_eq!(
            spot.spotlit(&stage(&[2, 3], &[2, 3])),
            Some(TileKey::screen(user(3)))
        );
    }

    #[test]
    fn a_spotlit_tile_that_leaves_and_a_new_call_give_the_grid_back() {
        let mut spot = Spotlight::default();
        spot.observe(Some(call(1)), []);
        spot.pressed(TileKey::camera(user(2)), &stage(&[2, 3], &[]));
        assert_eq!(spot.spotlit(&stage(&[3], &[])), None, "they left");
        spot.observe(Some(call(2)), []);
        assert_eq!(spot.spotlit(&stage(&[2, 3], &[])), None, "a new call");
    }
}
