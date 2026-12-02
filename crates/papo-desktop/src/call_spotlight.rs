//! Which picture the call's stage spotlights (`docs/design.md` §17.2): a press on a tile
//! spotlights it, and a press on the spotlit one (or its Show everyone) puts everyone back. The
//! newest screen share takes the spotlight by itself, unless someone is spotlit by hand; your own
//! share never does. Show everyone puts every share's spotlight back until a newer share starts.
//!
//! Otherwise the featured picture follows the speaker (Christian, 2026-12-02, replacing "no
//! active-speaker switching"): whoever talks with their camera on, else the camera already
//! featured, else the newest camera; it moves to a new speaker no sooner than
//! [`SPEAKER_HOLD`] after its last move, so it never jumps between words or people talking over
//! each other. Your own camera is never featured.
//!
//! Owns the selection, kept per call, and which tiles the stage has; the stage's look is the
//! views'.

use std::time::{Duration, Instant};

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

/// The least time between two moves of the featured picture to a new speaker.
pub(crate) const SPEAKER_HOLD: Duration = Duration::from_secs(3);

/// The stage's selection for the client's call.
#[derive(Debug, Default)]
pub(crate) struct Spotlight {
    call: Option<(AccountId, CallAttemptId)>,
    /// The tile spotlit by a press, while it is on the stage (gone, it is forgotten, so coming
    /// back doesn't spotlight it again).
    by_hand: Option<TileKey>,
    /// Others' screen shares, oldest first.
    shares: Vec<TileKey>,
    /// Others' cameras, oldest turned on first.
    cameras: Vec<TileKey>,
    /// The shares Show everyone put back, while they last: none takes the spotlight again.
    put_back: Vec<TileKey>,
    /// Show everyone was the last choice: nothing is featured in its place (brought here, the
    /// featured picture would otherwise come straight back) until a tile is spotlit.
    everyone_chosen: bool,
    /// The camera the speaker rule features, and when it last moved there.
    speaker: Option<(TileKey, Instant)>,
}

impl Spotlight {
    /// The client's call is `call`, with `people` on its stage now; a new call starts with
    /// everyone in the grid.
    ///
    /// The speaker rule moves at `now`; returns when it would move to a waiting speaker, to
    /// look again then.
    pub(crate) fn observe(
        &mut self,
        call: Option<(AccountId, CallAttemptId)>,
        people: &[Person],
        now: Instant,
    ) -> Option<Instant> {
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
        let others = || people.iter().filter(|person| !person.you);
        keep_in_order(
            &mut self.shares,
            others()
                .filter(|person| person.sharing)
                .map(|person| TileKey::screen(person.user)),
        );
        keep_in_order(
            &mut self.cameras,
            others()
                .filter(|person| person.camera)
                .map(|person| TileKey::camera(person.user)),
        );
        let shares = &self.shares;
        self.put_back.retain(|share| shares.contains(share));
        let talking: Vec<TileKey> = others()
            .filter(|person| person.talking && person.camera)
            .map(|person| TileKey::camera(person.user))
            .collect();
        // Someone featured who is still talking stays, whoever else cuts in.
        let featured = self.speaker.map(|(tile, _)| tile);
        let next = if featured.is_some_and(|tile| talking.contains(&tile)) {
            None
        } else {
            talking.first().copied()
        };
        self.follow_speaker(next, now)
    }

    /// The speaker rule: the featured camera moves to `talking` (someone talking with their
    /// camera on) once [`SPEAKER_HOLD`] passed since its last move; a featured camera that went
    /// off gives way at once. Returns when a waiting speaker would be featured.
    fn follow_speaker(&mut self, talking: Option<TileKey>, now: Instant) -> Option<Instant> {
        let current = self.speaker.filter(|(tile, _)| self.cameras.contains(tile));
        let Some((tile, since)) = current else {
            let first = talking.or_else(|| self.cameras.last().copied());
            self.speaker = first.map(|tile| (tile, now));
            return None;
        };
        match talking {
            Some(next) if next != tile => {
                let due = since + SPEAKER_HOLD;
                if now >= due {
                    self.speaker = Some((next, now));
                    None
                } else {
                    Some(due)
                }
            }
            _ => None,
        }
    }

    /// The one picture featured (the floating video, §17.4; the stage's spotlight unless the
    /// Grid is chosen): the spotlit tile, else the newest share, else the speaker's camera,
    /// else the newest camera.
    pub(crate) fn featured(&self, on_stage: &[TileKey]) -> Option<TileKey> {
        self.spotlit(on_stage)
            .or_else(|| {
                self.newest_share()
                    .filter(|share| on_stage.contains(share) && !self.put_back.contains(share))
            })
            .or_else(|| {
                self.speaker
                    .map(|(tile, _)| tile)
                    .filter(|tile| on_stage.contains(tile))
            })
            .or_else(|| {
                self.cameras
                    .iter()
                    .rev()
                    .copied()
                    .find(|camera| on_stage.contains(camera))
            })
    }

    /// The tile spotlit by hand among `on_stage`, if one is (a share's own spotlight aside).
    pub(crate) fn by_hand(&self, on_stage: &[TileKey]) -> Option<TileKey> {
        self.by_hand.filter(|hand| on_stage.contains(hand))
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
            self.spotlight(tile);
        }
    }

    /// `tile` spotlit by hand (a tile's layout dropdown), whatever was before.
    pub(crate) fn spotlight(&mut self, tile: TileKey) {
        self.by_hand = Some(tile);
        self.everyone_chosen = false;
    }

    /// Show everyone: the grid back, and every share's spotlight put back.
    pub(crate) fn everyone(&mut self) {
        self.by_hand = None;
        self.put_back.clone_from(&self.shares);
        self.everyone_chosen = true;
    }

    /// A spotlight layout was chosen: the featured picture takes the stage again.
    pub(crate) fn feature_again(&mut self) {
        self.everyone_chosen = false;
    }

    /// Whether Show everyone was the last choice (`everyone_chosen`).
    pub(crate) fn everyone_chosen(&self) -> bool {
        self.everyone_chosen
    }

    fn newest_share(&self) -> Option<TileKey> {
        self.shares.last().copied()
    }
}

/// `kept` follows `now`: what went goes, what came is added at the end, the rest keep their
/// order.
fn keep_in_order(kept: &mut Vec<TileKey>, now: impl Iterator<Item = TileKey>) {
    let now: Vec<TileKey> = now.collect();
    kept.retain(|tile| now.contains(tile));
    for tile in now {
        if !kept.contains(&tile) {
            kept.push(tile);
        }
    }
}

#[cfg(test)]
#[path = "call_spotlight_tests.rs"]
mod tests;
