//! What views read of the custom emoji images (`docs/design.md` §9, Emoji; §14.4, Animate GIFs
//! and emoji): each emoji's look now, still or moving as the view draws it.
//!
//! Owns the snapshot and the choice between an emoji's still and its animation; what is kept
//! and asked for is the store's (`emoji_images`).

use std::collections::HashMap;
use std::sync::Arc;

use papo_sdk::{AccountId, Uuid};
use rune::Pixels;

use super::EmojiKey;

/// What a view draws for an emoji now.
#[derive(Clone, Debug)]
pub(crate) enum EmojiLook {
    /// Not here yet: its square is reserved.
    Loading,
    /// Its image, decoded (its first frame, or its animation); `aspect` is width over height.
    Ready { pixels: Pixels, aspect: f32 },
    /// It could not be fetched or decoded: its `:name:` shows as text (§9).
    Failed,
}

impl PartialEq for EmojiLook {
    /// The same look: two images are the same when they are the same pixels.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (EmojiLook::Loading, EmojiLook::Loading) | (EmojiLook::Failed, EmojiLook::Failed) => {
                true
            }
            (
                EmojiLook::Ready { pixels, aspect },
                EmojiLook::Ready {
                    pixels: other,
                    aspect: other_aspect,
                },
            ) => pixels.signature() == other.signature() && aspect == other_aspect,
            _ => false,
        }
    }
}

// An aspect is a finite ratio of two sides, never NaN, so equality is total.
impl Eq for EmojiLook {}

impl std::hash::Hash for EmojiLook {
    /// Hashes as [`PartialEq`] compares, so a look can be part of a row's `memo` version. An
    /// animation's signature stays the same while it plays (Rune steps its frames itself), so a
    /// moving emoji doesn't rebuild its row; switching between still and moving does.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        if let EmojiLook::Ready { pixels, aspect } = self {
            pixels.signature().hash(state);
            aspect.to_bits().hash(state);
        }
    }
}

/// One emoji as the store holds it for views: its look with the first frame, and its
/// animation's pixels once decoded (drawn in the same box: same aspect).
#[derive(Clone)]
pub(super) struct Kept {
    pub(super) still: EmojiLook,
    pub(super) moving: Option<Pixels>,
}

/// What every emoji draws as now: a cheap snapshot views read. Animated emoji move only in
/// looks made [`moving`](Self::moving); otherwise they show their first frame.
#[derive(Clone, Default)]
pub(crate) struct EmojiLooks {
    pub(super) kept: Arc<HashMap<EmojiKey, Kept>>,
    moving: bool,
}

impl EmojiLooks {
    /// Whether these are the very looks `other` holds (nothing landed between them, and the
    /// same still or moving).
    pub(crate) fn same(&self, other: &EmojiLooks) -> bool {
        Arc::ptr_eq(&self.kept, &other.kept) && self.moving == other.moving
    }

    /// The same images, animated ones moving when `moving` (Animate GIFs and emoji on, or the
    /// message pointed at), else at their first frame.
    #[must_use]
    pub(crate) fn moving(&self, moving: bool) -> EmojiLooks {
        EmojiLooks {
            kept: Arc::clone(&self.kept),
            moving,
        }
    }

    /// Whether animated emoji move in these looks.
    pub(crate) fn is_moving(&self) -> bool {
        self.moving
    }

    /// What emoji `key` draws as; loading until asked and landed.
    pub(crate) fn look(&self, key: EmojiKey) -> EmojiLook {
        let Some(kept) = self.kept.get(&key) else {
            return EmojiLook::Loading;
        };
        match (&kept.still, &kept.moving) {
            (EmojiLook::Ready { aspect, .. }, Some(moving)) if self.moving => EmojiLook::Ready {
                pixels: moving.clone(),
                aspect: *aspect,
            },
            (still, _) => still.clone(),
        }
    }

    /// What the custom emoji of `account` that `content` names draw as, in order: part of a
    /// memoized row's version, so the row redraws as their images land.
    pub(crate) fn of_content(
        &self,
        account: AccountId,
        content: &papo_sdk_ui::message_content::MessageContent,
    ) -> Vec<EmojiLook> {
        crate::timeline::content::custom_emoji_ids(content)
            .into_iter()
            .map(|id| self.look(EmojiKey { account, id }))
            .collect()
    }

    /// What account `account`'s emoji at `emoji` (ranges of a text) draw as.
    pub(crate) fn of(
        &self,
        account: AccountId,
        emoji: &[(std::ops::Range<usize>, Uuid)],
    ) -> Vec<(std::ops::Range<usize>, EmojiLook)> {
        emoji
            .iter()
            .map(|(range, id)| (range.clone(), self.look(EmojiKey { account, id: *id })))
            .collect()
    }
}
