//! Animated emoji's animations (`docs/design.md` §14.4, Animate GIFs and emoji): which are
//! asked for, what each holds once Rune decoded it, and the budget they share: past it the
//! least recently moving go back to their first frame, never one a view draws moving now.
//!
//! Part of the store (`emoji_images`); deciding which views draw moving is the shell's.

use std::sync::Arc;

use rune::Pixels;

use papo_sdk::AccountId;

use super::{EmojiFailure, EmojiImages, EmojiJob, EmojiKey};

/// The most bytes the kept animations hold (Rune's figure for each, frames and mips), with
/// [`MOVING_ESTIMATE_BYTES`] for each animation decoding. Past it an animated emoji shows its
/// first frame until older animations go.
pub(super) const MOVING_BYTES: u64 = 64 * 1024 * 1024;

/// What an animation decoding is counted at until Rune says: the most Rune keeps of one
/// animation's frames before it streams them instead (with one canvas a frame).
const MOVING_ESTIMATE_BYTES: u64 = 4 * 1024 * 1024;

/// An emoji's animation, decoded by Rune.
pub(crate) struct Moving {
    pub(crate) pixels: Pixels,
    /// What Rune holds for it (`rune::Image::decoded_bytes`).
    pub(crate) bytes: u64,
}

/// How far an animated emoji's animation has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Animation {
    /// Not asked for (or let go).
    Unasked,
    /// Decoding.
    Asked,
    /// Kept, holding `bytes`.
    Kept { bytes: u64 },
    /// Its bytes could not be read (offline, the server): asked again once the account
    /// reconnects, still meanwhile.
    FetchFailed,
    /// It didn't decode as an animation: the emoji stays still.
    Failed,
}

impl EmojiImages {
    /// Whether `key`'s image is animated, as its first frame's decode found.
    pub(crate) fn is_animated(&self, key: EmojiKey) -> bool {
        self.entries.get(&key).is_some_and(|entry| entry.animated)
    }

    /// Whether `key`'s image is animated and a view wanted it moving at the last want, its
    /// animation not yet asked for: a still that just landed so asks for the next want.
    pub(crate) fn wants_animation(&self, key: EmojiKey) -> bool {
        self.entries.get(&key).is_some_and(|entry| {
            entry.animated
                && entry.moving_used == self.tick
                && entry.animation == Animation::Unasked
        })
    }

    /// Moving job `job` ended with `moving`, or why it has none: a failed fetch is asked
    /// again once the account reconnects; an image that didn't decode as an animation stays
    /// still. Returns whether a view draws something else now.
    pub(crate) fn moved(&mut self, job: &EmojiJob, moving: Result<Moving, EmojiFailure>) -> bool {
        let asked = self
            .current(job)
            .is_some_and(|entry| entry.animation == Animation::Asked);
        if !asked {
            return false;
        }
        let (animation, changed) = match moving {
            Err(EmojiFailure::Fetch) => (Animation::FetchFailed, false),
            Err(EmojiFailure::Decode) => (Animation::Failed, false),
            Ok(moving) => match Arc::make_mut(&mut self.looks.kept).get_mut(&job.key) {
                Some(kept) => {
                    kept.moving = Some(moving.pixels);
                    let bytes = moving.bytes;
                    (Animation::Kept { bytes }, true)
                }
                // Nothing drawn to move: asked again with its still.
                None => (Animation::Unasked, false),
            },
        };
        if let Some(entry) = self.current(job) {
            entry.animation = animation;
        }
        changed
    }

    /// Account `account` is connected again: animations whose fetch failed are asked for
    /// anew at the next want.
    pub(super) fn animations_reconnected(&mut self, account: AccountId) {
        for (key, entry) in &mut self.entries {
            if key.account == account && entry.animation == Animation::FetchFailed {
                entry.animation = Animation::Unasked;
            }
        }
    }

    /// The bytes the animations hold, those decoding counted at their estimate.
    fn moving_bytes(&self) -> u64 {
        self.entries
            .values()
            .map(|entry| match entry.animation {
                Animation::Asked => MOVING_ESTIMATE_BYTES,
                Animation::Kept { bytes } => bytes,
                Animation::Unasked | Animation::FetchFailed | Animation::Failed => 0,
            })
            .sum()
    }

    /// Lets the least recently moving animations go (never one wanted moving now) until one
    /// more decoding fits [`MOVING_BYTES`]. Returns whether it does.
    pub(super) fn make_room(&mut self) -> bool {
        let tick = self.tick;
        let fits = |held: u64| held + MOVING_ESTIMATE_BYTES <= MOVING_BYTES;
        let mut held = self.moving_bytes();
        if fits(held) {
            return true;
        }
        let mut idle: Vec<(u64, EmojiKey, u64)> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.moving_used != tick)
            .filter_map(|(key, entry)| match entry.animation {
                Animation::Kept { bytes } => Some((entry.moving_used, *key, bytes)),
                _ => None,
            })
            .collect();
        idle.sort_unstable_by_key(|(used, ..)| *used);
        let kept = Arc::make_mut(&mut self.looks.kept);
        for (_, key, bytes) in idle {
            if fits(held) {
                break;
            }
            if let Some(entry) = self.entries.get_mut(&key) {
                entry.animation = Animation::Unasked;
            }
            if let Some(look) = kept.get_mut(&key) {
                look.moving = None;
            }
            held -= bytes;
        }
        fits(held)
    }
}
