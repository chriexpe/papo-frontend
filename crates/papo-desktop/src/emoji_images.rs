//! Custom emoji images as content draws them (`docs/design.md` §9, Emoji): each emoji's first
//! frame decoded once, to fit the largest box it is drawn in (jumbo at the window's scale), and
//! kept while a view still wants it, up to [`MAX_KEPT`] emoji; an animated one's animation
//! decoded too once a view would draw it moving (§14.4, Animate GIFs and emoji), and kept within
//! a budget (`animations`).
//!
//! Pure: it decides which images to fetch and keeps what landed. The bytes are the SDK's
//! (`MediaService::fetch` on the emoji's source; the catalog lists them into the store), the
//! fetching and decoding run off the UI thread in `shell::emoji_images`, and the drawing is
//! `timeline::content`'s and the composer's. Views read `looks`' snapshot.

use std::collections::HashMap;
use std::sync::Arc;

use papo_sdk::{AccountId, CustomEmoji, MediaSource, Uuid};
use rune::Pixels;

mod animations;
mod drawing;
mod looks;
use animations::Animation;
pub(crate) use animations::Moving;
pub(crate) use drawing::{EmojiPlace, emoji_square, inline_image, with_images};
use looks::Kept;
pub(crate) use looks::{EmojiLook, EmojiLooks};

/// The most decoded emoji kept: at most `DECODE_MAX_PX`² × 4 bytes each, so about 26 MiB.
const MAX_KEPT: usize = 256;

/// The longest side an emoji is decoded to, in device pixels: jumbo (3.4 × the largest text
/// size, 16 pt) at a scale of two and a half.
pub(crate) const DECODE_MAX_PX: u32 = 160;

/// One account's emoji.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct EmojiKey {
    pub(crate) account: AccountId,
    pub(crate) id: Uuid,
}

/// What a job decodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EmojiFetch {
    /// The first frame, and whether there are more.
    Still,
    /// The animation.
    Moving,
}

/// A fetch to run: emoji `key`'s image from `source`, decoded as `fetch` says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EmojiJob {
    pub(crate) key: EmojiKey,
    pub(crate) source: MediaSource,
    pub(crate) fetch: EmojiFetch,
}

/// An emoji's first frame, decoded.
pub(crate) struct Still {
    pub(crate) pixels: Pixels,
    /// Width over height.
    pub(crate) aspect: f32,
    /// The image has more than one frame.
    pub(crate) animated: bool,
}

struct Entry {
    /// The image's revision (the emoji's creation time), so a re-created emoji is fetched anew.
    revision: String,
    /// The last tick a view wanted it.
    used: u64,
    /// The last tick a view wanted it moving.
    moving_used: u64,
    /// Its fetch failed (offline, the server): asked again when the account reconnects. A
    /// failed decode is not.
    fetch_failed: bool,
    /// Its image has more than one frame, as its first frame's decode found.
    animated: bool,
    animation: Animation,
}

/// Why an emoji's image is not here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EmojiFailure {
    /// Its bytes could not be read: worth asking again once connected.
    Fetch,
    /// Its bytes are not an image Papo decodes: final.
    Decode,
}

/// The decoded emoji images.
#[derive(Default)]
pub(crate) struct EmojiImages {
    entries: HashMap<EmojiKey, Entry>,
    looks: EmojiLooks,
    tick: u64,
}

impl EmojiImages {
    /// What every emoji draws as now, animated ones still (see [`EmojiLooks::moving`]).
    pub(crate) fn looks(&self) -> EmojiLooks {
        self.looks.clone()
    }

    /// A new pass of wants starts: what the [`want`](Self::want)s up to the next pass name is
    /// what the views want now (every account's), so nothing they want is let go for another.
    pub(crate) fn begin_pass(&mut self) {
        self.tick = self.tick.wrapping_add(1);
    }

    /// The views want `emojis` of `account` in this pass ([`begin_pass`](Self::begin_pass));
    /// those `moving` says draw moving. Returns the
    /// fetches to start: an emoji not yet asked for (or asked for at an older revision), and
    /// the animation of an animated one wanted moving, while the animations fit their budget.
    pub(crate) fn want<'a>(
        &mut self,
        account: AccountId,
        emojis: impl IntoIterator<Item = &'a CustomEmoji>,
        moving: impl Fn(Uuid) -> bool,
    ) -> Vec<EmojiJob> {
        let tick = self.tick;
        let mut jobs = Vec::new();
        let mut animations = Vec::new();
        for emoji in emojis {
            let key = EmojiKey {
                account,
                id: emoji.id,
            };
            let wants_moving = moving(emoji.id);
            match self.entries.get_mut(&key) {
                Some(entry) if entry.revision == emoji.created_at => {
                    entry.used = tick;
                    if wants_moving {
                        entry.moving_used = tick;
                        if entry.animated && entry.animation == Animation::Unasked {
                            animations.push(EmojiJob {
                                key,
                                source: emoji.source(),
                                fetch: EmojiFetch::Moving,
                            });
                        }
                    }
                }
                _ => {
                    self.entries.insert(
                        key,
                        Entry {
                            revision: emoji.created_at.clone(),
                            used: tick,
                            moving_used: if wants_moving { tick } else { 0 },
                            fetch_failed: false,
                            animated: false,
                            animation: Animation::Unasked,
                        },
                    );
                    Arc::make_mut(&mut self.looks.kept).remove(&key);
                    jobs.push(EmojiJob {
                        key,
                        source: emoji.source(),
                        fetch: EmojiFetch::Still,
                    });
                }
            }
        }
        self.evict();
        for job in animations {
            if !self.make_room() {
                break;
            }
            if let Some(entry) = self.entries.get_mut(&job.key) {
                entry.animation = Animation::Asked;
                jobs.push(job);
            }
        }
        jobs
    }

    /// Emoji `ids` of `account` that a view names but its catalog lacks (it changed since the
    /// content was parsed): they show their name (§9). Returns whether a view draws something
    /// else now.
    pub(crate) fn unknown(
        &mut self,
        account: AccountId,
        ids: impl IntoIterator<Item = Uuid>,
    ) -> bool {
        let kept = Arc::make_mut(&mut self.looks.kept);
        let mut changed = false;
        for id in ids {
            let key = EmojiKey { account, id };
            let failed = kept
                .get(&key)
                .is_some_and(|kept| kept.still == EmojiLook::Failed);
            if self.entries.remove(&key).is_some() || !failed {
                kept.insert(
                    key,
                    Kept {
                        still: EmojiLook::Failed,
                        moving: None,
                    },
                );
                changed = true;
            }
        }
        changed
    }

    /// Account `account` is connected again: emoji whose fetch failed are asked for anew at
    /// the next want, loading meanwhile. Returns whether a view draws something else now.
    pub(crate) fn reconnected(&mut self, account: AccountId) -> bool {
        let retried: Vec<EmojiKey> = self
            .entries
            .iter()
            .filter(|(key, entry)| key.account == account && entry.fetch_failed)
            .map(|(key, _)| *key)
            .collect();
        let kept = Arc::make_mut(&mut self.looks.kept);
        for key in &retried {
            self.entries.remove(key);
            kept.remove(key);
        }
        self.animations_reconnected(account);
        !retried.is_empty()
    }

    /// Still job `job` ended with `still`, or why it has none. Returns whether a view draws
    /// something else now.
    pub(crate) fn landed(&mut self, job: &EmojiJob, still: Result<Still, EmojiFailure>) -> bool {
        let Some(entry) = self.current(job) else {
            return false;
        };
        entry.fetch_failed = matches!(still, Err(EmojiFailure::Fetch));
        // A still replaces what was drawn, its animation with it.
        entry.animation = Animation::Unasked;
        let look = match still {
            Ok(still) => {
                entry.animated = still.animated;
                EmojiLook::Ready {
                    pixels: still.pixels,
                    aspect: still.aspect,
                }
            }
            Err(_) => EmojiLook::Failed,
        };
        Arc::make_mut(&mut self.looks.kept).insert(
            job.key,
            Kept {
                still: look,
                moving: None,
            },
        );
        true
    }

    /// Account `account` is gone: its images go too.
    pub(crate) fn forget(&mut self, account: AccountId) {
        self.entries.retain(|key, _| key.account != account);
        Arc::make_mut(&mut self.looks.kept).retain(|key, _| key.account != account);
    }

    /// `job`'s entry, when it is still the one `job` was asked for (not evicted, not
    /// re-created at another revision since).
    fn current(&mut self, job: &EmojiJob) -> Option<&mut Entry> {
        let MediaSource::Emoji { revision, .. } = &job.source else {
            return None;
        };
        self.entries
            .get_mut(&job.key)
            .filter(|entry| entry.revision == *revision)
    }

    /// Keeps the [`MAX_KEPT`] most recently wanted, never one still loading nor one the views
    /// want now (more than that shown at once keeps them all rather than flicker).
    fn evict(&mut self) {
        let over = self.entries.len().saturating_sub(MAX_KEPT);
        if over == 0 {
            return;
        }
        let tick = self.tick;
        let mut settled: Vec<(u64, EmojiKey)> = self
            .entries
            .iter()
            .filter(|(key, entry)| entry.used != tick && self.looks.kept.contains_key(key))
            .map(|(key, entry)| (entry.used, *key))
            .collect();
        settled.sort_unstable_by_key(|(used, _)| *used);
        let kept = Arc::make_mut(&mut self.looks.kept);
        for (_, key) in settled.into_iter().take(over) {
            self.entries.remove(&key);
            kept.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests;
